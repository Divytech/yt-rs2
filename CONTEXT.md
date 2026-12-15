# Project & Conversation Context (`yt-rs` & `ytm-rs`)

**2026-12-15 handoff**  Phase 9 is in progress. Start at [PROGRESS.md](PROGRESS.md) and [the phase report](docs/PHASE9.md). The following historic snapshot predates Phases 7 and 8. The active standalone workspace is the checkout root.

This document captures the full context, chronological history, verified architecture, host environment, and user workstyle from the development session so any AI model or engineer can pick up seamlessly from **Phase 7** onward without losing decisions, constraints, or lessons learned.

See [ENHANCEMENT_PHASE.md](ENHANCEMENT_PHASE.md) for the **verbatim as-is prompts** and **completed work ledger** for **Phases 0–6**, and [PROGRESS.md](PROGRESS.md) for the live per-edit verification audit log inside the repository.

---

## 1. Workspace Topology & Strict Boundaries

| Path | Role | Git / Modification Rule |
| --- | --- | --- |
| `reference/` (and local `../`, `d:\Bot\ytm-rs`) | Read-only `ytm-rs` v0.4.2 architectural reference (`src/`, `vendor/`, `assets/`, `locales/`, desktop manifests, `LICENSE`, `Cargo.toml`/`Cargo.lock`) | **DO NOT modify or compile into `yt-rs`'s workspace.** `reference/LICENSE` is `GPL-3.0-only` (architecture study only, never copy code). Excludes `site/` (`43.3 MiB`), `docs/` images (`13.6 MiB`), `.git/`, `target/`, and `ytm-rs.exe`. |
| Repository root (`.`, `d:\Bot\ytm-rs\yt-rs`) | Standalone native desktop YouTube client in Rust (`[workspace]` package in [Cargo.toml](Cargo.toml)) | **Primary project repository** (`https://github.com/Divytech/yt-rs.git`, branch `main`). All Rust code, Cargo commands, local builds (`dist/`, `target/` gitignored), tests, benchmarks, and docs (`PROGRESS.md`, `ARCHITECTURE.md`, etc.) live here. |

> **Important Handoff Rule:** Never confuse the two crates. `ytm-rs` ([reference/](reference/) / `../`) is an audio-first YouTube Music desktop client (`GPL-3.0-only`) bundled read-only solely for architectural reference ([REFERENCE_ANALYSIS.md](REFERENCE_ANALYSIS.md)) in Phases 7+. `yt-rs` is a separate GPU-decoded native YouTube **video** desktop client written from scratch here (`src/`). Keep `target/` / `dist/` / `*.exe` / `*.dll` / caches gitignored via [.gitignore](.gitignore).

---

## 2. User Workstyle, Communication Preferences & Strict Rules

Future AI models collaborating with the user should adapt immediately to these observed preferences:

1. **Incremental, gated execution ("step by step is way better"):**
   - The user prefers breaking work into numbered steps or phases, seeing a clear plan first when asked (`"show ur plan and do not edit unntill i approve"`, `"dont start yet just ans my ques"`), and advancing via concise triggers (`"next"`, `"nxt"`, `"go"`, `"step 4 go"`).
   - Never jump ahead into unapproved edits or start the next Phase automatically after completing a Phase report.

2. **Concise, direct explanations in plain language:**
   - When explaining bugs, fixes, or trade-offs, keep explanations short, practical, and easy to understand (`"explain in easy short way what happen and what was fix"`, `"what u prefer and why in short"`). Avoid bloated walls of prose during Q&A.

3. **Three Mandatory Discipline Overlays (`/gravitas` + `/ponytail` + `/karpathy`):**
   - Persisted permanently in [AGENTS.md](AGENTS.md):
     - **Read before editing:** Always read [PROGRESS.md](PROGRESS.md), [ARCHITECTURE.md](ARCHITECTURE.md), target files, callers, and existing tests before mutating code.
     - **Surgical simplicity (YAGNI / Ponytail):** Favor minimal diffs, `std` / OS APIs / already-locked dependencies (`--locked`) over new crates or speculative abstractions. Delete dead code rather than leaving shims. Annotate deliberate ceilings with `// ponytail: <ceiling>; upgrade when <condition>`.
     - **Continuity audit trail:** Update [PROGRESS.md](PROGRESS.md) after every completed step/phase (and [ENHANCEMENT_PHASE.md](ENHANCEMENT_PHASE.md) whenever a new enhancement phase prompt is completed).

4. **Strict Verification Gates & Runnable Output Expectations:**
   - After final edits in every implementation step/phase, all of these must pass cleanly before claiming completion:
     1. `cargo fmt --check`
     2. `cargo check --locked --all-targets`
     3. `cargo clippy --locked --all-targets -- -D warnings`
     4. `cargo test --locked` (all tests green, zero skipped/relaxed assertions)
     5. `cargo build --release --locked` staged locally to `dist/yt-rs.exe` beside `dist/libmpv-2.dll` (kept out of Git via `.gitignore`)
     6. Real runtime checks against `dist/yt-rs.exe` (both browse routes and actual video playback) with exact observed numbers.
   - The user frequently tests the produced `.exe` personally with real Google accounts and real YouTube videos (e.g., TMKOC episodes, 4K60 HDR, Shorts). Never treat "build succeeded" or mocked unit tests alone as proof that live playback works.

5. **Clean Workspace Hygiene & Strict Honesty:**
   - Only remove `.exe` builds or Rust target/Cargo caches when the user explicitly requests it; never delete user artifacts unasked.
   - Keep scope clean ("one change per PR / per phase"): when adding extra changes later blurs scope (like `hi-IN` translations during the `Play All` PR), keep work strictly scoped.
   - Report upstream blocks, disabled features, or hardware limits **honestly** (e.g., YouTube `LOGIN_REQUIRED` anti-bot challenges on anonymous host IP, disabled comment mutations without OAuth/PO-token flows, `d3d11va` WGL failure requiring `auto-safe`/`d3d11va-copy`, untested non-Windows platforms). Never fabricate benchmarks or test counts.

---

## 3. Complete Chronological History of This Session

### Act I — `ytm-rs` "Play All" Button Contribution
- **Goal:** Add a **Play all** pill button next to `< >` navigation arrows on non-podcast song shelves (`Home`, `Explore Top songs`, `Moods & genres`) in the parent `ytm-rs` app (`d:\Bot\ytm-rs`), matching the user's reference screenshot.
- **Process & Outcome:**
  - Inspected `ytm-rs`, researched which YouTube Music shelves carry `Play all`, planned scope, compiled a standalone `ytm-rs.exe`, and verified locally.
  - Briefly explored updating `locales/hi-IN/interface.ftl`, then **reverted** all translation changes at user request to honor `CONTRIBUTING.md`'s *"one pull request, one change"* rule.
  - Committed cleanly on fork `https://github.com/Divytech/ytm-rs` as commit `6b15a26 Song shelves: Play all queues all visible songs` (`1188` passing tests, `0` warnings) and prepared the ready-to-paste PR description.

### Act II — Conception & Prototype Steps 1–5 of `yt-rs`
- **Core Idea:** User asked if a genuine native, lightweight desktop **YouTube (`yt-rs`)** client could be built in Rust with the same efficiency as `ytm-rs`.
- **Technical Strategy Agreed:**
  - Reject Electron/CEF/WebView UI stacks in favor of native `eframe`/`egui` (`Glow` OpenGL) + runtime-loaded `libmpv` (`FFmpeg` + hardware decode).
  - Smart codec + hardware decode selection (`AV1 > VP9 > H.264` for capable iGPUs/GPUs like the user's Radeon 680M; automatic `H.264`/lower-res/CPU fallback on older hardware so modern PCs decode 4K60 effortlessly while older laptops don't choke).
  - Created independent directory `d:\Bot\ytm-rs\yt-rs\` and built iteratively across **Prototype Steps 1–5**:
    - **Step 1 (Backend / Stream Probe):** Built standalone InnerTube `WEB` search/browse + `VISIONOS` `/player` + `/next` `visitorData` bootstrap and `--probe` CLI (`3` tests).
    - **Step 2 & 2.1 (Hardware Video Window & 4K60 HDR Un-throttling):** Added `libloading` loader for `libmpv-2.dll`, offscreen GL FBO (`flip_y = 0`). **User testing caught 4K stuttering while 1080p played smoothly** -> root-caused YouTube CDN's ~3.2 Mbps single-stream throttle + 4K60 HDR shader cost -> fixed via custom `ytchunk://` `2 MiB` bounded `Range:` reader with lookahead (`50–93 Mbps`) and `profile=fast` + `hdr-compute-peak=no` + `tone-mapping=hable`.
    - **Step 3 (Desktop Browse & Watch UI):** Added `Home`/`Search`/`Watch` pages, async `ThumbCache`, related videos, seek/chapters/quality/fullscreen UI, and fixed the `"Sign in to continue"` player gate via fresh `/next` `visitorData` provisioning (`12` tests).
    - **Step 4 & 4.1 (Auth, Captions, SponsorBlock & Silent Fallback Audio Fix):** Added `--login` `tao`/`wry` subprocess + Windows Credential Manager `keyring` vault + `SAPISIDHASH`, fallback client chain, JSON3 captions, and SponsorBlock skipping. **User testing while signed in on a TMKOC episode reported video playing with zero audio** -> root-caused `IOS`/`ANDROID` fallback audio URLs returning `HTTP 403` past `1 MiB` (while `mpv` quietly dropped `aid=0`) and `cookie_store` leaking browse cookies into anonymous player requests -> fixed via separate `256 KiB` audio chunks (`CHUNK_AUDIO`), `IOS_PRODUCER`, `audio_reachable` validation, isolated anonymous `player_http`, `mpv_wait_event` draining, and red `NO AUDIO (aid=...)` telemetry (`15` tests).
    - **Step 5 (Release Bundle & Fonts):** Enabled `eframe` `system_fonts` (Devanagari/Unicode UI text), headless E2E UI test (`16` tests), packaged `dist/yt-rs.exe` + `dist/libmpv-2.dll`, and produced a lightweight source-only archive upon user request.

### Act III — Structured Enhancement Phases 0–6
Following Prototype Steps 1–5, development shifted into formal senior-engineering Enhancement Phases (full verbatim prompts and deliverables are preserved in [ENHANCEMENT_PHASE.md](ENHANCEMENT_PHASE.md)):
- **Phase 0 (Architecture & Modular Refactoring):** Decomposed prototype into 13 acyclic subsystems + 61-line `main.rs`, wrote core docs (`ARCHITECTURE.md`, `REFERENCE_ANALYSIS.md`, `BENCHMARKS.md`, `ROADMAP.md`, `KNOWN_ISSUES.md`), parity verified (`17` tests).
- **Phase 1 (Security, Correctness & Stability Hardening):** Hardened C-ABI panic fences, FFI/GL RAII, trusted `libmpv` loading, `ytchunk://` aliases/bounds/`Content-Range`, auth/vault epoch locking, cancellation generations, structured `AppError` (`36` tests).
- **Phase 2 (Advanced Native Video Playback Engine):** Replaced polling with `mpv_set_wakeup_callback` + 28 observed properties + `PlaybackState` FSM (`0 Hz` idle/paused), codec/quality/audio policies, 3-step recovery + `*.googlevideo.com` edge failover, HDR tone-mapping, 3-slot `GL_TIMESTAMP` GPU timing (`libplacebo` fix!), full controls & Stats for Nerds (`43` tests).
- **Phase 3 (Networking, Adaptive Streaming & Buffer Optimization):** Shared HTTP/1.1 keep-alive pool, `BufferProfile` (`LowLatency`/`Balanced`/`Unstable`/`MemorySaver`), `NetMetrics` EWMA, coalesced LRU multi-worker `ytchunk://` scheduler (`416`/`429`/`2s` slow-drip failover/`403` latch), `AbrController` hysteresis, bounded quick-recovery (`53` tests). *(Host note: during Phase 3, an interrupted `winget` update temporarily removed MSVC `link.exe` / Windows SDK libs until the user completed the VS Build Tools repair.)*
- **Phase 4 (Resource & Performance Optimization):** Bounded Tokio (`2` worker / `4` blocking), lazy `MpvPlayer` init (`3–4 ms` first UI), visibility/minimize GL gating, `24 MiB` byte-LRU `ThumbCache` (`<=640x360`), virtualized `show_rows` grids, `[profile.release]` `fat` LTO (`11.07 MiB` exe, `57` tests; live `/player` playback was blocked at that moment by YouTube's anonymous IP `LOGIN_REQUIRED` gate).
- **Phase 5 (Persistent Storage, Local Library & Intelligent Caching):** Implemented here through SQLite schemas, dedicated DB worker, repo, disk cache, backups, portability, and Step 5 persistence (`Step 3523`), then **completed by another agent (Codex)** (`STORAGE.md`, Library/Storage UI, `74` tests, 12,000-row benchmark, signed-in 4K/1080p playback follow-up) plus partial Phase 6 start (`verify_phase6.ps1`, initial link/discovery modules, `82` tests) before Codex hit its usage cap (`Step 3606` handoff back to this session).
- **Phase 6 (Comprehensive YouTube Feature Expansion):** Completed & verified cleanly here (`91` passing tests, `0` Clippy warnings, SQLite `v1 -> v2` migration + `playback_queue`, 12-route `DiscoverySnapshot` with scroll/filter restore, universal links + HTTPS/CDN sanitizers, channel About/Community/Chips/Search, official `startMillis` chapters, translated/styled captions + transcripts, opt-in `api/enrich.rs` RYD/DeArrow/SponsorBlock/LiveChat/confirmed `AccountActionKind`, zero-alloc `CardFilter` + shortcuts, `dist/yt-rs.exe` `15,844,864` B, `verify_phase6.ps1` 8/8 `browse` + `60.0` fps `4K60 AV1` live playback).

---

## 4. Technical Snapshot Entering Phase 7

### Verified Host & Toolchain Environment
- **OS & Shell:** Windows 11, Windows PowerShell 5.1 (use `;` instead of `&&`; `rg` is **not** installed — use `Select-String`).
- **Hardware:** `AMD Ryzen 7 7735HS with Radeon Graphics` (`16` logical cores), `AMD Radeon(TM) 680M` (`2048 MiB` VRAM, `hwdec=auto-safe` -> `d3d11va-copy`).
- **Media Engine:** `mpv v0.42.0-269-gafd386480` (`libmpv API 2.7`) via local `dist/libmpv-2.dll` (`123,267,584` B, gitignored).

### Current Codebase State (`yt-rs/`)
- **Source tree:** 54 `.rs` files under `src/`:
  - `src/main.rs`, `src/backend.rs`, `src/error.rs`, `src/diagnostics.rs`, `src/platform.rs`, `src/thumbs.rs`
  - `src/api/{mod,models,links,browse_parse,discovery,media_parse,enrich,innertube}.rs`
  - `src/app/{mod,state,actions,discovery,library,runner,tests}.rs`
  - `src/auth/{mod,session,vault,webview}.rs`
  - `src/mpv/{mod,ffi,player,state}.rs`
  - `src/render/{mod,gl_video}.rs`
  - `src/storage/{mod,models,schema,dirs,global,repo_library,disk_cache,backup,portability,worker}.rs`
  - `src/streams/{mod,resolver,chunked,net,quality,abr}.rs`
  - `src/ui/{mod,helpers,components,controls,discovery,library_views,pages}.rs`
- **Locked Dependencies ([Cargo.toml](Cargo.toml)):** Rust Edition 2024, `eframe 0.37` (`glow`, `default_fonts`, `system_fonts`, `accesskit`), `tokio 1`, `reqwest 0.12` (`default-tls`, `gzip`, `json`, `cookies`), `rusqlite 0.44` (`bundled`, `backup`), `image 0.25.10`, `libloading 0.8`, `tao 0.37.1`, `wry 0.57.0`, `keyring 3.6.3`, `directories 6.0.0`, `serde`/`serde_json 1`, `sha1 0.10.7`.
- **Database Schema Versions:** `library.db` `user_version = 2` (includes `playback_queue` & Phase 6 preference columns); `cache.db` `user_version = 1` (includes anonymized SHA-1 `"search:<hex>"` public search fallback).
- **Latest Verification Metrics:** `91 passed; 0 failed` tests, `0` Clippy warnings, local release `dist/yt-rs.exe` `15,844,864` B, live `verify_phase6.ps1` `browse` (8/8 `exit=0`, `100–132 MiB` WS, `0.00–0.16%` steady CPU), live `4K60 AV1` `playback` (`60.0` fps, `3.69%` steady CPU, `489.2 MiB` WS, `0` rebuffers).

### Documentation Map & Next Step
- **Where to read first:** [AGENTS.md](AGENTS.md), [PROGRESS.md](PROGRESS.md), [ARCHITECTURE.md](ARCHITECTURE.md), [ENHANCEMENT_PHASE.md](ENHANCEMENT_PHASE.md).
- **Detail specs & known limits:** [STORAGE.md](STORAGE.md), [PHASE6.md](PHASE6.md), [BENCHMARKS.md](BENCHMARKS.md), [KNOWN_ISSUES.md](KNOWN_ISSUES.md), [ROADMAP.md](ROADMAP.md).
- **Next Recommended Work:** **Phase 7 — Native Desktop Integration** (OS SMTC media session controls, URL/file associations + single-instance handoff via `parse_youtube_link`, event-driven tray/power behavior). Complete **UI/UX visual redesign** only when **Phase 9** begins.
