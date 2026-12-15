# Enhancement Phases Ledger (`yt-rs`)

This file preserves **every verbatim Enhancement Phase prompt (as-is)** alongside **the verified work done** for each phase of `yt-rs` in this repository. Phase 8 is documented in [the production report](docs/PHASE8_REPORT.md).

For shared project context and user engineering workflow, see [CONTEXT.md](CONTEXT.md). For step-by-step code verification logs, see [PROGRESS.md](PROGRESS.md).

## Phase Index

| Phase | Title | Verdict | Tests (`cargo test --locked`) | Release `yt-rs.exe` |
| --- | --- | --- | --- | --- |
| Phase 0 | Architecture and Modular Refactoring | `PASS` | `17 passed` | `11,625,472` B |
| Phase 1 | Security, Correctness and Stability Hardening | `PASS` | `36 passed` | `11,846,656` B |
| Phase 2 | Advanced Native Video Playback Engine | `PASS` | `43 passed` | `12,180,480` B |
| Phase 3 | Networking, Adaptive Streaming and Buffer Optimization | `PASS` | `53 passed` | `12,289,536` B |
| Phase 4 | Comprehensive Resource and Performance Optimization | `PARTIAL` *(Host IP `LOGIN_REQUIRED` block on `/player`)* | `57 passed` | `11,068,416` B (`fat` LTO) |
| Phase 5 | Persistent Storage, Local Library and Intelligent Caching | `PASS` *(Storage + signed-in playback follow-up)* | `74 passed` | `14,268,928` B |
| Phase 6 | Comprehensive YouTube Feature Expansion | `PASS` | `91 passed` | `15,844,864` B |
| Phase 7 | Native Desktop Integrations | `PASS` *(Windows live verification + CI)* | `102 passed` | Verified on Windows |
| Phase 8 | Production Readiness, Security Audit, Packaging & Distribution | Code passed. Packaging follow-up in Phase 9 | 110 passed | 16,784,896 B baseline |
| Phase 9 | Native UI, motion and certification | In progress, release on hold | 119 passed | 17,070,080 B. [Chat history, artifacts and remaining work](docs/PHASE9.md) |

---

## Phase 0 — Architecture and Modular Refactoring

### Original Prompt (As-Is)

````markdown
# Phase 0 — Architecture and Modular Refactoring

Act as a senior Rust architect, systems engineer, and multimedia application developer.

## Workspace context

The current parent directory contains the complete ytm-rs reference project. Our project, yt-rs, is located inside it.

- Treat the parent ytm-rs project as a read-only architectural and implementation reference.
- All development, modifications, documentation, builds, and tests must occur inside yt-rs.
- Do not clone or download the reference repository again.
- Do not modify, delete, or restructure any reference project files.
- Ensure all Cargo commands target the yt-rs manifest.
- Maintain independent dependencies, configuration, and build artifacts.

## Project objective

Build a genuinely native, lightweight, high-performance YouTube desktop client in Rust.

Prioritize:

- Low RAM and CPU consumption.
- Minimal startup time.
- Hardware-accelerated video decoding.
- Smooth and responsive native UI.
- Reliable networking and playback.
- Security and correctness.
- Maintainability and AI-agent development efficiency.

## Step 1 — Reference analysis

Study the existing local ytm-rs implementation and compare it with yt-rs.

Investigate its:

- Module organization.
- Application state management.
- Asynchronous backend.
- Request cancellation and stale response prevention.
- Networking and buffering.
- Stream recovery.
- Image caching.
- Authentication and credential management.
- Rendering and UI components.
- Resource management.
- Platform integrations.
- Performance optimizations.

Identify reusable architectural concepts, implementation weaknesses, and differences between audio and video playback requirements.

Do not blindly replicate the reference architecture or copy code without considering licensing and attribution requirements.

## Step 2 — Establish baseline

Before modifying yt-rs:

- Inspect all existing source files.
- Read its AGENTS.md and PROGRESS.md.
- Record build, lint, and test results.
- Record existing runtime functionality.
- Establish reproducible performance measurements.
- Identify existing bugs separately from refactoring tasks.

## Step 3 — Modular refactoring

Refactor yt-rs into small, dedicated, cohesive modules.

Separate responsibilities into appropriate subsystems:

- Application state and orchestration.
- Asynchronous backend.
- YouTube API and response parsing.
- Stream resolution and selection.
- Network streaming and buffering.
- Playback engine.
- Raw libmpv FFI.
- GPU rendering.
- Authentication and credential storage.
- UI pages and reusable components.
- Thumbnail caching.
- Diagnostics.
- Platform-specific functionality.

Keep main.rs minimal.

Prefer files around 100–300 lines where natural. Do not enforce arbitrary file-size limits or create unnecessary abstractions.

Preserve existing functionality, public interfaces, ownership relationships, thread safety, resource lifetimes, and rendering performance.

Retain the existing technology stack:

- Rust
- egui / eframe
- Glow / OpenGL
- libmpv / FFmpeg
- Tokio
- reqwest

Do not introduce new dependencies, features, or unrelated optimizations during this phase.

## Step 4 — Verification

Perform incremental, reviewable changes.

After each meaningful extraction, run formatting, compilation, Clippy, and tests against the yt-rs manifest.

Verify applicable runtime functionality and compare performance against the baseline.

Do not fabricate test results or claim unverified functionality works.

## Step 5 — Documentation

Maintain concise documentation inside yt-rs:

- AGENTS.md — permanent engineering rules and workspace boundaries.
- ARCHITECTURE.md — module responsibilities, dependency direction, ownership, and threading.
- PROGRESS.md — completed work and verification results.
- ROADMAP.md — upcoming development phases.
- REFERENCE_ANALYSIS.md — relevant findings from the local ytm-rs source.
- BENCHMARKS.md — reproducible performance measurements.
- KNOWN_ISSUES.md — existing bugs, security concerns, and technical debt.

Avoid duplicating information across documents.

## Completion criteria

- Clean and modular architecture.
- Clear subsystem boundaries.
- Minimal application entry point.
- Existing behavior preserved.
- All existing tests retained.
- No unnecessary dependencies or abstractions.
- No unintended performance regressions.
- Reference project remains completely unmodified.
- Codebase is easier for humans and AI agents to understand and extend.

Complete Phase 0 before proceeding to security hardening, playback improvements, performance optimization, or feature expansion.
````

### Work Done & Verified Outcomes

- **Verdict:** `PASS` (`0` Clippy warnings, `17 passed; 0 failed` tests, release `yt-rs.exe` `11,625,472` B).
- **Reference Audit & Baseline:** Audited read-only parent `../` (`ytm-rs` v0.4.2, `GPL-3.0-only`), documenting reusable patterns (epoch/generation stale guards, coalesced range reader, frame pacing) and pitfalls to avoid (monolithic `ui::App` / `pages.rs`, `GPL` code copying) in `yt-rs/REFERENCE_ANALYSIS.md`; established baseline build and runtime benchmarks (`4K30 AV1` & `4K60 HDR`) in `yt-rs/BENCHMARKS.md`.
- **Modular Refactoring:** Decomposed the 6 prototype files (`5,487` lines total) into 13 focused DAG subsystems (`api`, `app`, `auth`, `backend`, `diagnostics`, `error`, `mpv`, `platform`, `render`, `streams`, `thumbs`, `ui`) with a `61`-line `src/main.rs` and zero new dependencies or regressions.
- **Documentation Created:** `yt-rs/AGENTS.md`, `yt-rs/ARCHITECTURE.md`, `yt-rs/PROGRESS.md`, `yt-rs/ROADMAP.md`, `yt-rs/REFERENCE_ANALYSIS.md`, `yt-rs/BENCHMARKS.md`, and `yt-rs/KNOWN_ISSUES.md`.

---

## Phase 1 — Security, Correctness and Stability Hardening

### Original Prompt (As-Is)

````markdown
# Phase 1 — Security, Correctness and Stability Hardening

Act as a senior Rust systems engineer, application security engineer, and multimedia engineer.

Continue development of yt-rs from its current refactored state.

The parent ytm-rs project is available locally as a read-only reference. All modifications, builds, tests, and documentation must remain within yt-rs.

## 1. Preparation

- Read AGENTS.md, ARCHITECTURE.md, PROGRESS.md, KNOWN_ISSUES.md, and other relevant project documentation.
- Verify that Phase 0 is complete.
- Inspect the current implementation rather than relying on outdated file paths or previous assumptions.
- Establish a clean build and test baseline.
- Study relevant implementations in the local ytm-rs reference where useful.

## 2. Rust safety and FFI audit

Audit every unsafe block and all libmpv bindings.

Pay particular attention to:

- Raw pointer ownership and lifetimes.
- Concurrent stream read and cancellation callbacks.
- Mutable and shared reference aliasing.
- Callback context lifetime.
- Thread safety and synchronization.
- C ABI compatibility.
- String and buffer boundaries.
- OpenGL context affinity.
- Resource destruction order.
- Partial initialization failures.
- Panics crossing FFI boundaries.

Minimize unsafe code and isolate it behind safe interfaces.

Document the safety invariants of every remaining unsafe operation.

Do not introduce unnecessary allocations, texture copies, locks, or synchronization overhead into the video rendering path.

## 3. Authentication and credential security

Investigate and resolve:

- In-flight requests restoring credentials after sign-out.
- Account switching and session-generation races.
- Concurrent cookie rotation.
- Plaintext temporary authentication-cookie files.
- Credential exposure through logs or Debug implementations.
- Incomplete credential deletion.
- Unsafe browser security configuration.
- Untrusted authentication subprocess behavior.

Use secure operating-system credential storage.

Evaluate the existing authentication mechanism against supported authorization practices. Do not weaken browser security protections or assume that the reference project's authentication implementation is inherently safe.

Ensure signed-out functionality remains independent of account authentication.

## 4. Networking correctness

Audit the custom HTTP streaming implementation.

Ensure:

- Correct HTTP status validation.
- Strict Content-Range validation.
- Bounded response sizes.
- Proper handling of truncated responses.
- Correct seek offsets and end-of-file behavior.
- Reliable request cancellation.
- Appropriate connection and request timeouts.
- Bounded memory consumption.
- Safe handling of unexpected server responses.
- No unbounded retry loops.
- No stale prefetch results corrupting newer playback requests.

Study the local ytm-rs streaming implementation for relevant design patterns, but account for the substantially higher bandwidth and memory requirements of video playback.

## 5. Asynchronous correctness

Introduce explicit request identities or generation identifiers where needed.

Prevent stale responses from overwriting current application state during:

- Rapid video switching.
- Navigation.
- Repeated searches.
- Account switching.
- Sign-out.
- Quality changes.
- Comment loading.
- Caption selection.
- Feed refreshes.

Ensure cancelled or superseded operations cannot mutate current state.

Avoid introducing a heavyweight event bus or unnecessary architectural abstractions.

## 6. Native library and process security

Audit dynamic library loading and external executable invocation.

- Restrict libmpv loading to explicitly trusted locations.
- Prevent accidental loading from untrusted working directories.
- Validate library initialization and compatibility.
- Audit subprocess arguments and environment handling.
- Ensure child processes terminate correctly.
- Prevent sensitive information from appearing in logs, process arguments, or temporary files.

## 7. Resource management

Audit the lifecycle of:

- libmpv handles.
- OpenGL textures and framebuffers.
- Decoder resources.
- HTTP connections.
- Background tasks.
- Worker threads.
- Thumbnail textures.
- Authentication windows.
- Subprocesses.

Ensure resources are released correctly during shutdown, initialization failure, video switching, cancellation, and error recovery.

Prefer idiomatic Rust ownership and RAII over manual resource management where practical.

## 8. Error handling

Introduce meaningful, structured errors where necessary.

Distinguish network failures, authentication failures, playback failures, parsing failures, cancellation, and unavailable content.

Avoid silently swallowing important errors.

User-facing errors should be understandable, actionable, and free from sensitive information.

Keep detailed technical diagnostics separate from the normal interface.

## 9. Regression testing

Add targeted tests for every confirmed defect.

Cover malformed HTTP responses, cancellation races, stale asynchronous responses, credential invalidation, resource cleanup, rapid navigation, repeated video switching, and initialization failures.

Use mock servers and sanitized fixtures where appropriate.

Run:

- cargo fmt --check
- cargo check --locked --all-targets
- cargo clippy --locked --all-targets -- -D warnings
- cargo test --locked
- cargo build --release --locked

Perform applicable runtime verification on the actual application.

Never fabricate test results, benchmark numbers, or runtime verification.

## 10. Engineering constraints

- Preserve the modular architecture established in Phase 0.
- Retain the existing technology stack.
- Do not introduce new features.
- Do not redesign the UI.
- Do not perform speculative performance optimizations.
- Do not blindly copy reference code.
- Minimize new dependencies.
- Preserve hardware acceleration and GPU rendering performance.
- Make incremental, reviewable changes.
- Keep the project functional after each completed change.

## 11. Final audit

Review all changes independently before declaring the phase complete.

Update PROGRESS.md, ARCHITECTURE.md, KNOWN_ISSUES.md, BENCHMARKS.md, and relevant security documentation.

Produce a final report containing:

- Confirmed defects.
- Root causes.
- Implemented fixes.
- Regression tests.
- Actual runtime verification.
- Remaining security risks.
- Performance regressions, if any.
- Unresolved technical debt.
- Recommended Phase 2 implementation plan.

Do not proceed to Phase 2 until Phase 1 is complete or remaining blockers are explicitly documented.
````

### Work Done & Verified Outcomes

- **Verdict:** `PASS` (`0` Clippy warnings, `36 passed; 0 failed` tests with `+19` security/race/HTTP regression tests, release `yt-rs.exe` `11,846,656` B).
- **Rust Safety, FFI & GL RAII (`src/mpv/ffi.rs`, `src/render/gl_video.rs`, `src/mpv/player.rs`):** Restricted `libmpv-2.dll` loading to trusted directories (excluding untrusted CWD on Windows), verified `mpv_client_api_version() >> 16 == 2`, wrapped all `extern "C"` callbacks in panic fences (`catch_unwind`), eliminated stacked-borrows aliasing UB in `ytchunk://` via lock-free `CancelSignal` + `Mutex<ChunkReader>`, and hardened `MpvCore` / `GlVideoSurface` RAII teardown on init failure and shutdown.
- **Auth & Process Security (`src/auth/`, `src/streams/resolver.rs`):** Unified `AccountState` (`epoch`, `vault_epoch`, `session`, `visitor_data`) under one mutex so sign-out/concurrent cookie rotations never resurrect stale credentials; scrubbed volatile keyring buffers; enforced `stdin` nonce IPC on `--login` WebView2; created RAII `TempCookieJar` (`0o600` + Drop scrub) for `yt-dlp`.
- **HTTP Range, Async & Errors (`src/streams/chunked.rs`, `src/backend.rs`, `src/app/state.rs`, `src/error.rs`, `src/thumbs.rs`):** Enforced strict `206 Content-Range` / offset-`0` `200 OK` validation and bounded response reads; added `TaskSlots` abort handles and epoch/generation guards across rapid video/tab/account switching; moved thumbnail decoding to `spawn_blocking`; added `AppError` with `without_url()` / control-char sanitization.

---

## Phase 2 — Advanced Native Video Playback Engine

### Original Prompt (As-Is)

````markdown
# Phase 2 — Advanced Native Video Playback Engine

Act as a senior Rust systems engineer, multimedia engineer, and GPU performance engineer.

Continue developing yt-rs from its current modular and security-hardened state.

The parent ytm-rs project is available locally as a read-only reference. All modifications must remain inside yt-rs.

## 1. Preparation

- Read AGENTS.md, ARCHITECTURE.md, PROGRESS.md, BENCHMARKS.md, and KNOWN_ISSUES.md.
- Verify the completion of previous phases.
- Inspect the current playback implementation.
- Establish a reproducible playback performance baseline.
- Study relevant implementations in the local ytm-rs reference.
- Consult the libmpv API documentation corresponding to the installed library version.

Do not assume previously reported issues still exist.

## 2. Event-driven playback architecture

Replace fragile polling-based playback coordination with a properly defined playback state model.

Support the following states where applicable:

- Idle
- Resolving
- Loading
- Playing
- Paused
- Buffering
- Seeking
- SwitchingQuality
- Recovering
- Ended
- Error

Use libmpv lifecycle events, property observation, command responses, and render notifications.

Maintain clear separation between user playback intent, actual player state, buffering state, and pending operations.

Ensure outdated playback events cannot affect a newer video.

Avoid unnecessary polling, busy loops, and continuous UI redraws.

## 3. Video lifecycle management

Implement reliable transitions between videos.

Ensure:

- Previous video and audio cannot continue unintentionally.
- Superseded stream requests are cancelled.
- Playback commands are correctly associated with their intended media.
- Old subtitles and audio tracks are cleared.
- Rapid video switching does not cause crashes or inconsistent state.
- Resources are properly released.
- Playback completion and playback errors are distinguished.
- Repeat and autoplay behavior can be supported cleanly.

## 4. Intelligent hardware acceleration

Audit and improve existing hardware decoding.

Support AV1, VP9, H.264, and other applicable formats exposed by the media engine.

Select appropriate decoding methods based on actual hardware capabilities and platform support.

Implement controlled software fallback when hardware decoding fails.

Do not assume AV1 is always the most efficient codec.

Evaluate:

- Decoder compatibility.
- Resolution and frame-rate limits.
- Codec profile and bit depth.
- Hardware decoding availability.
- Decoder surface memory.
- CPU and GPU utilization.
- Copy-back overhead.
- Dropped frames.
- Energy efficiency.

Preserve the existing GPU-based OpenGL rendering path.

Investigate whether the current hardware decoding method introduces avoidable copies. Do not replace a stable rendering architecture without measurable benefits.

## 5. Stream and quality selection

Implement clearly defined quality modes:

- Auto
- Best available
- Data saver
- Battery saver
- Manual resolution and frame rate

Maintain accurate stream metadata, including resolution, FPS, codec, bitrate, dynamic range, and audio language.

Avoid silently selecting a lower-quality stream when the user explicitly requests a particular quality.

Keep stream-selection policy independent of the UI.

Prepare the architecture for genuinely adaptive quality selection in Phase 3, without introducing premature network adaptation algorithms.

## 6. Seamless quality switching

When changing video quality or codec, preserve:

- Current playback position.
- Playing or paused state.
- Volume and mute state.
- Playback speed.
- Selected audio language.
- Subtitle selection.
- Fullscreen or mini-player state.

Use actual player lifecycle events to determine when media is ready.

Minimize interruption during switching.

Do not claim seamless switching if the implementation necessarily reloads or buffers the stream.

Handle repeated quality changes without stale operations taking effect.

## 7. Playback error recovery

Implement bounded, cancellable recovery for:

- Expired stream URLs.
- Temporary network interruptions.
- Failed media initialization.
- Decoder failures.
- Missing audio or video tracks.
- Unexpected playback termination.

When necessary, resolve fresh stream URLs and restore the previous playback position.

Distinguish recoverable failures from unavailable or restricted content.

Use appropriate retry limits and backoff.

Avoid retry storms, infinite recovery loops, and repeated decoder initialization failures.

Coordinate recovery with the existing networking layer.

## 8. Seeking and timeline

Improve timeline responsiveness and seeking accuracy.

Support:

- Relative and absolute seeking.
- Keyboard seeking.
- Scrubbing.
- Fast and precise seeking modes.
- Chapter navigation when metadata is available.
- Accurate duration and position reporting.
- Buffered-range visualization where reliable.

Coalesce excessive seek requests during rapid scrubbing.

Do not allow repeated seeking to overwhelm the network or decoder.

Handle live streams and non-seekable media appropriately.

## 9. Audio subsystem

Implement or improve:

- Volume control.
- Mute and unmute.
- Multiple audio tracks and languages.
- Playback speed with pitch preservation.
- Audio output device selection.
- Audio-video synchronization.
- Optional audio normalization.

Use existing libmpv functionality instead of implementing custom audio processing unnecessarily.

Preserve audio quality and avoid clipping.

## 10. HDR and video presentation

Audit the complete video color pipeline.

Evaluate:

- HDR10 and HLG source handling.
- SDR and HDR display capabilities.
- HDR-to-SDR tone mapping.
- Color primaries and transfer characteristics.
- Video range handling.
- 8-bit and 10-bit decoding.
- Aspect ratio and video scaling.
- Frame pacing.

Expose appropriate settings only when supported by the current renderer.

Do not confuse decoding an HDR source with displaying genuine HDR output.

If the existing OpenGL framebuffer or platform integration cannot provide native HDR output, document the limitation and prioritize correct SDR tone mapping.

## 11. Playback controls

Implement the underlying functionality for:

- Play and pause.
- Stop.
- Volume and mute.
- Playback speed.
- Quality selection.
- Audio tracks.
- Subtitles.
- Frame stepping.
- Looping.
- Chapter navigation.
- Screenshots.
- Fullscreen.
- Mini-player.

Keep the existing UI functional. Do not perform a complete visual redesign during this phase.

## 12. Rendering and frame pacing

Audit the video rendering path.

Ensure:

- No unnecessary CPU readback.
- No unnecessary texture allocations per frame.
- No unnecessary framebuffer recreation.
- Correct OpenGL context ownership.
- Correct handling of resize and fullscreen transitions.
- Efficient render notification handling.
- Minimal rendering while paused or invisible.
- Stable audio-video synchronization.
- Appropriate frame presentation timing.

Investigate optional mpv-supported interpolation, but keep it disabled by default unless testing demonstrates a clear benefit.

Do not introduce expensive shaders or post-processing by default.

## 13. Playback diagnostics

Improve the existing Stats for Nerds functionality.

Report accurate measurements for:

- Video and audio codecs.
- Resolution and FPS.
- Hardware decoder in use.
- Dropped and delayed frames.
- Audio-video synchronization.
- Current playback state.
- Buffer duration.
- Network throughput.
- Selected stream bitrate.
- Render-call duration.
- Decoder fallback events.
- Recovery attempts.

Clearly distinguish CPU submission time from actual GPU execution time.

Do not expose signed URLs, authentication credentials, or other sensitive information.

Keep diagnostics optional.

## 14. Testing and benchmarking

Test applicable combinations of:

- 360p, 720p, 1080p, 1440p, and 2160p.
- 24, 30, and 60 FPS.
- AV1, VP9, and H.264.
- SDR and HDR sources.
- Hardware and software decoding.
- Quality switching.
- Audio language switching.
- Rapid seeking.
- Rapid video switching.
- Pause and resume.
- Fullscreen and mini-player.
- Network interruption and recovery.
- Long-duration playback.

Measure:

- Time to first video frame.
- Seek latency.
- Quality-switch interruption.
- Dropped frames.
- CPU utilization.
- GPU utilization.
- RAM and GPU memory usage.
- Idle and paused resource consumption.

Compare equivalent workloads against the previous baseline.

Run all required formatting, compilation, linting, testing, and release-build checks.

Perform real runtime verification. Never fabricate results.

## 15. Engineering constraints

- Retain Rust, egui, eframe, Glow, OpenGL, libmpv, Tokio, and reqwest.
- Preserve Phase 0 architectural boundaries.
- Preserve Phase 1 security and safety improvements.
- Keep files small and cohesive.
- Avoid unnecessary dependencies.
- Avoid speculative abstractions.
- Do not rewrite working multimedia functionality.
- Prefer native libmpv capabilities.
- Do not blindly copy audio-specific implementations from ytm-rs.
- Keep existing features functional.
- Make incremental, measurable improvements.

## 16. Completion report

Update the relevant project documentation.

Report:

- Implemented playback improvements.
- Architectural changes.
- Before-and-after benchmarks.
- Confirmed hardware decoding capabilities.
- HDR output limitations.
- Regression test results.
- Remaining playback issues.
- Known platform limitations.
- Recommended Phase 3 networking and adaptive buffering plan.

Do not proceed to Phase 3 automatically.
````

### Work Done & Verified Outcomes

- **Verdict:** `PASS` (`0` Clippy warnings, `43 passed; 0 failed` tests, release `yt-rs.exe` `12,180,480` B; full `360p`–`2160p60` / `24`/`30`/`60fps` / `H.264`/`VP9`/`AV1` / `SDR`/`HDR10` live matrix verified).
- **Event-Driven Playback FSM (`src/mpv/ffi.rs`, `src/mpv/state.rs`, `src/mpv/player.rs`):** Replaced polling with `mpv_set_wakeup_callback`, `28` observed properties, `command_async`, non-blocking `demuxer-cache-state` `seekable-ranges` parsing, and `PlaybackPhase`/`PlaybackState` FSM (`0 Hz` wakeups while `Idle`/`Paused`/`Ended`/`Error`; `expected_uri` + `playlist_entry_id` + `file_loaded` correlation).
- **Decode, Quality & Recovery (`src/streams/quality.rs`, `src/api/media_parse.rs`, `src/streams/chunked.rs`):** Added `DynamicRange`/`bit_depth`/audio language parsing, independent `QualityMode` + `HwProfile` codec selection + controlled CPU fallback, `8s` `PlayerClient` timeout, `*.googlevideo.com` `second_host` failover, and 3-attempt bounded recovery.
- **Audio, HDR, Controls, GL Timing Fix & Diagnostics (`src/render/gl_video.rs`, `src/ui/`):** Added pitch-preserved speed, `-16 LUFS` loudnorm, live WASAPI device switcher, frame step, PNG screenshots (`Pictures/yt-rs/`), HDR-to-SDR `ToneMapping` selector, optional interpolation (off by default), coalesced timeline scrubbing (`120 ms`), and collapsible Stats for Nerds. Caught & fixed `GL_TIME_ELAPSED` collision with `libplacebo` using a 3-slot `GL_TIMESTAMP` ring (`0.64 ms` CPU GL, `2.04–4.11 ms` GPU GL, `0` steady drops at 4K60 HDR10).

---

## Phase 3 — Networking, Adaptive Streaming and Buffer Optimization

### Original Prompt (As-Is)

````markdown
# Phase 3 — Networking, Adaptive Streaming and Buffer Optimization

Act as a senior Rust networking engineer, multimedia streaming engineer, and performance optimization specialist.

Continue developing yt-rs from its current state.

The parent ytm-rs project is available locally as a read-only reference. All development must remain inside yt-rs.

The objective is to achieve fast, reliable, bandwidth-efficient video streaming with minimal buffering, bounded memory consumption, responsive seeking, and intelligent quality selection.

## 1. Preparation and reference study

- Read AGENTS.md, ARCHITECTURE.md, PROGRESS.md, BENCHMARKS.md, and KNOWN_ISSUES.md.
- Verify the completion of previous phases.
- Inspect the current networking, buffering, stream resolution, and playback implementations.
- Study the local ytm-rs streaming implementation, particularly parallel downloading, buffer management, seek prioritization, cancellation, and retries.
- Identify which reference techniques are suitable for video playback.
- Establish reproducible networking and playback benchmarks before modifying anything.

Do not blindly copy audio-specific chunk sizes, concurrency limits, or memory budgets.

## 2. HTTP transport optimization

Audit the existing reqwest networking layer.

Evaluate and improve:

- Shared HTTP client instances.
- Connection pooling and reuse.
- DNS and TLS connection overhead.
- HTTP/2 support where available.
- Connection and request timeouts.
- Persistent connections.
- Redirect handling.
- Streaming response bodies.
- Request cancellation.
- Connection lifecycle management.

Avoid creating a new HTTP client for every request.

Do not disable TLS verification or other security protections.

Evaluate alternative transport configurations only when measurements demonstrate a meaningful benefit.

## 3. HTTP range-based streaming

Audit and improve the existing custom seekable streaming implementation.

Ensure:

- Correct byte-range requests.
- Strict validation of HTTP status and Content-Range.
- Correct handling of partial responses.
- Accurate content-length and EOF detection.
- Bounded response allocations.
- Correct handling of truncated responses.
- Safe integer arithmetic.
- Consistent media representation across downloaded ranges.

Handle HTTP 200, 206, 416, and other relevant responses according to their actual semantics.

Do not interpret an unexpected complete response as the requested byte range.

Preserve Phase 1 safety fixes.

## 4. Intelligent download scheduler

Implement or improve a bounded download scheduler.

Prioritize work in this order where appropriate:

1. Data currently required by the demuxer.
2. Audio required to prevent playback interruption.
3. Data surrounding an active seek position.
4. Near-future playback data.
5. Optional background prefetching.

Support controlled concurrent range requests where measurements justify them.

Ensure:

- Duplicate requests are coalesced.
- Overlapping requests do not waste bandwidth.
- Concurrent requests remain bounded.
- Outdated requests are cancelled.
- Downloads from superseded videos cannot corrupt current buffers.
- Audio cannot be indefinitely starved by video requests.
- Backpressure prevents uncontrolled queue growth.

Avoid unnecessary scheduling complexity.

## 5. Adaptive chunk sizing

Evaluate fixed-size versus adaptive chunk downloading.

Consider:

- Available bandwidth.
- Round-trip latency.
- Stream bitrate.
- Current buffer occupancy.
- Playback speed.
- Recent seeking behavior.
- Memory pressure.
- HTTP request overhead.

Use smaller requests when rapid seeking or low startup latency requires them.

Consider larger requests during stable sequential playback when beneficial.

Do not hardcode unverified chunk sizes as universally optimal.

Benchmark alternative configurations and document the selected defaults.

## 6. Bounded buffer management

Design a coordinated buffering strategy across:

- Custom HTTP stream buffers.
- In-flight download responses.
- Audio buffers.
- Video buffers.
- libmpv demuxer cache.
- Backward-seek cache.

Account for total memory consumption rather than treating every cache independently.

Prevent excessive duplication between the custom streaming layer and libmpv.

Use explicit byte budgets and appropriate eviction policies.

Avoid retaining an entire video in RAM.

Support configurable buffering policies for different network conditions.

Investigate optional disk-backed buffering only if there is a demonstrated requirement.

## 7. Adaptive buffer policy

Introduce configurable buffering profiles where useful:

- Low latency.
- Balanced.
- Unstable connection.
- Memory saver.

Adapt buffering decisions according to measured bitrate, network throughput, buffer health, playback speed, and recent interruptions.

Avoid excessive prefetching when playback is paused, stopped, or nearing completion.

Handle high-bitrate 4K60 video without unnecessarily allocating hundreds of megabytes for lower-quality streams.

Keep all buffers strictly bounded.

## 8. Responsive seeking

Optimize seeking across cached and uncached regions.

When a seek occurs:

- Preserve useful cached data when appropriate.
- Invalidate obsolete scheduling decisions.
- Cancel unnecessary prefetch requests.
- Prioritize the byte ranges requested by the demuxer.
- Resume sequential prefetching only when the new playback position is established.

Coalesce rapid seek requests.

Do not assume a linear mapping between video timestamps and byte offsets for variable-bitrate or containerized media.

Let the demuxer determine required byte ranges.

Test forward seeking, backward seeking, repeated scrubbing, and seeking near EOF.

## 9. Network estimation

Implement reliable network throughput estimation.

Distinguish:

- Actual downloaded bytes.
- Transfer duration.
- Request startup latency.
- Cached reads.
- Aggregate throughput across concurrent downloads.
- Estimated media consumption bitrate.

Use a smoothed estimator with appropriate handling of outliers.

Do not confuse CDN peak burst throughput with sustained available bandwidth.

Account for playback speed and separate audio bitrate.

Expose meaningful measurements through the existing diagnostics system.

## 10. Adaptive quality selection

Implement genuine adaptive quality behavior using the Phase 2 stream-selection architecture.

Consider:

- Sustained network throughput.
- Current buffer health.
- Available stream representations.
- Actual video and audio bitrate.
- Display resolution.
- Hardware decoder capabilities.
- Dropped frames.
- User-configured quality limits.
- Data saver and battery saver preferences.

Introduce conservative safety margins, hysteresis, and cooldown periods.

Downgrade quality when necessary to prevent repeated buffering.

Upgrade quality only after sustained improvement.

Prevent frequent oscillation between adjacent quality levels.

Manual quality selection must override automatic adaptation.

Do not describe progressive byte-range streaming as seamless DASH adaptation. If switching representations requires reloading libmpv, account for that interruption in the adaptation policy.

Preserve playback position, audio selection, subtitles, playback speed, and pause state during quality changes.

## 11. Stream expiration and recovery

Integrate networking recovery with the Phase 2 playback state machine.

Handle:

- Expired media URLs.
- Temporary CDN failures.
- Interrupted downloads.
- Connection resets.
- Request timeouts.
- Rate limiting.
- Unexpected HTTP responses.

Use bounded retries and appropriate backoff.

Respect Retry-After where applicable.

Distinguish expired URLs from unrelated authorization failures.

Coordinate fresh URL resolution so multiple failed range requests do not independently trigger duplicate recovery operations.

Only reuse cached byte ranges when the replacement URL is verified to represent compatible media bytes.

Avoid retry storms and infinite recovery loops.

## 12. Bandwidth efficiency

Minimize unnecessary network traffic.

Measure:

- Bytes downloaded versus bytes consumed.
- Data discarded after seeking.
- Data discarded after video switching.
- Duplicate range downloads.
- Retry overhead.
- Unused prefetch data.

Stop unnecessary downloads promptly.

Do not prefetch unrelated media by default.

Avoid downloading an entire video merely because sufficient bandwidth is available.

Support sensible optional limits for data-sensitive users.

## 13. Compare against native libmpv networking

Benchmark the custom Rust HTTP streaming implementation against libmpv's standard networking path wherever technically compatible.

Use equivalent media URLs, codecs, resolutions, and network conditions.

Compare:

- Startup latency.
- Seeking latency.
- Buffering interruptions.
- Sustained throughput.
- CPU overhead.
- RAM consumption.
- Network efficiency.
- Recovery reliability.

Keep the custom implementation only where it provides demonstrable benefits or necessary functionality.

Do not maintain a complicated custom transport solely because it was inspired by ytm-rs.

## 14. Live stream compatibility

Distinguish ordinary seekable video-on-demand streams from live, HLS, DASH, and non-seekable sources.

Use appropriate existing libmpv capabilities for supported live formats.

Do not force finite-file byte-range buffering onto incompatible live media.

Document unsupported streaming scenarios clearly.

## 15. Diagnostics

Improve Stats for Nerds with accurate networking information:

- Estimated available bandwidth.
- Current media bitrate.
- Audio and video buffer occupancy.
- Buffered playback duration.
- Active download requests.
- Pending requests.
- Chunk sizes.
- Cache hits and misses.
- Downloaded and consumed bytes.
- Discarded bytes.
- Retry count.
- URL refresh count.
- Rebuffer count and duration.
- Adaptive quality decisions.

Keep diagnostic collection lightweight.

Never expose sensitive URLs, cookies, or credentials.

## 16. Testing and controlled benchmarks

Create reproducible network tests using local mock HTTP servers and controlled network conditions where possible.

Test:

- Stable high-speed connections.
- Slow connections.
- High-latency connections.
- Fluctuating bandwidth.
- Connection interruption and restoration.
- Truncated responses.
- Invalid HTTP ranges.
- Rate limiting.
- URL expiration.
- Rapid seeking.
- Repeated quality changes.
- Rapid video switching.
- Playback cancellation.
- Concurrent audio and video downloads.
- Long-duration playback.
- High-bitrate 4K60 playback.

Measure before-and-after:

- Time to first video frame.
- Seek-to-resume latency.
- Rebuffer count.
- Total rebuffer duration.
- Quality-switch interruption.
- Peak and average RAM usage.
- CPU utilization.
- Downloaded bytes versus consumed bytes.
- Cancellation latency.
- Recovery success rate.

Compare equivalent workloads rather than unrelated videos or network conditions.

Run all mandatory formatting, compilation, linting, test, and release-build checks.

Never fabricate benchmark results.

## 17. Engineering constraints

- Preserve the existing technology stack.
- Preserve modular architecture and previous security fixes.
- Keep the streaming layer independently testable.
- Avoid unnecessary dependencies and abstractions.
- Prefer bounded memory and concurrency.
- Avoid excessive allocations and data copying.
- Do not redesign the UI.
- Do not implement unrelated features.
- Preserve hardware acceleration and native GPU rendering.
- Adapt the local ytm-rs reference rather than blindly copying it.

## 18. Completion report

Update PROGRESS.md, ARCHITECTURE.md, BENCHMARKS.md, ROADMAP.md, and KNOWN_ISSUES.md as applicable.

Report:

- Implemented networking improvements.
- Buffer architecture.
- Memory budgets and concurrency limits.
- Selected transport configuration and justification.
- Adaptive quality policy.
- Native libmpv versus custom streaming benchmark results.
- Before-and-after performance.
- Regression test results.
- Remaining limitations.
- Recommended Phase 4 resource optimization plan.

Do not proceed to Phase 4 automatically.
````

### Work Done & Verified Outcomes

- **Verdict:** `PASS` (`0` Clippy warnings, `53 passed; 0 failed` tests, release `yt-rs.exe` `12,289,536` B; verified `ytchunk://` vs native `libmpv` HTTPS and 4 `BufferProfile` workloads).
- **Transport, Scheduler & Buffers (`src/api/innertube.rs`, `src/streams/net.rs`, `src/streams/chunked.rs`):** Unified `InnerTubeSession`, `ThumbCache`, and `StreamRegistry` onto a single HTTP/1.1 keep-alive pool (`build_http_client`); built `BufferProfile` (`LowLatency`, `Balanced`, `Unstable`, `MemorySaver`), concurrent EWMA `NetMetrics` (filtering `<512 KiB` bursts), adaptive chunk sizing (`192 KiB` startup/seek -> `512 KiB..2 MiB` video, `64..256 KiB` audio), LRU budget eviction, single-flight coalescing, seek-obsolete cancellation, pause prefetch freeze, `416` & cancellable `429 Retry-After` backoff, `2s` `<64 KiB` slow-drip `Connection: close` failover, `forbidden_latched`, and live/HLS bypass.
- **Adaptive Bitrate & Recovery (`src/streams/abr.rs`, `src/app/state.rs`):** Implemented hysteresis/cooldown-guarded `AbrController` inside `QualityMode::Auto` (`8s` downgrade / `18s` upgrade cooldowns, manual modes strictly locked) plus bounded `quick_recoveries <= 3` per `20s` window and full networking telemetry in Stats for Nerds.
- **Measured Gains & Environment Note:** Halved `1080p60` cold startup vs native `libmpv` (`4201 -> 2366 ms`), cut `120s` seek latency (`2804 -> 732 ms`), and scaled 4K60 HDR10 from stalled `21 Mbps` native to sustained `92–123 Mbps` (`59.9 fps`, `0` rebuffers). Resolved a host Visual Studio Build Tools / Windows SDK repair interruption mid-phase before running full tests and release benchmarks.

---

## Phase 4 — Comprehensive Resource and Performance Optimization

### Original Prompt (As-Is)

````markdown
# Phase 4 — Comprehensive Resource and Performance Optimization

Act as a senior Rust performance engineer, GPU engineer, and native desktop application optimization specialist.

Continue developing yt-rs from its current state.

The complete parent ytm-rs project is available locally as a read-only reference. All modifications must remain inside yt-rs.

The objective is to make yt-rs genuinely lightweight, responsive, energy-efficient, and suitable for continuous daily use without sacrificing existing functionality or playback quality.

## 1. Preparation

- Read all relevant project documentation.
- Verify completion of previous phases.
- Inspect the current implementation rather than relying on outdated architectural assumptions.
- Study performance-related implementations in the local ytm-rs reference.
- Identify actual hardware, operating system, graphics driver, display refresh rate, and multimedia capabilities.
- Establish reproducible baseline measurements before modifying code.

Use release builds for performance comparisons.

Do not optimize based solely on theoretical assumptions.

## 2. Performance profiling infrastructure

Establish repeatable profiling and benchmarking tools.

Measure:

- Process working set.
- Private memory consumption.
- Peak memory usage.
- CPU utilization.
- Per-thread CPU activity.
- GPU video decoding utilization.
- GPU rendering utilization.
- Dedicated and shared GPU memory.
- Disk activity.
- Network activity.
- Thread count.
- Handle count.
- Context switches.
- Application wake-ups.
- Frame times.
- Startup duration.
- Power consumption where measurable.

Include child processes such as authentication windows and external extractors in relevant measurements.

On integrated GPUs, distinguish shared system memory from dedicated GPU memory without double-counting allocations.

Use appropriate platform-specific profiling tools, including Windows Performance Recorder and Windows Performance Analyzer where available.

Add a reproducible benchmark script or internal diagnostic command.

Profiling instrumentation must not introduce significant overhead into normal release builds.

## 3. CPU optimization

Profile actual CPU hotspots before making changes.

Investigate:

- Unnecessary application update loops.
- Continuous property polling.
- Repeated JSON parsing.
- Excessive string allocation.
- Unnecessary cloning of application state.
- Repeated formatting operations.
- Image decoding on inappropriate threads.
- Excessive task creation.
- Lock contention.
- Redundant network processing.
- Unnecessary memory copies.
- Busy waiting.

Use event-driven processing wherever appropriate.

Move expensive operations away from the UI thread.

Do not introduce additional threads merely to reduce apparent utilization of an existing thread.

Prefer efficient ownership, borrowing, and appropriate data structures over speculative micro-optimizations.

## 4. Idle and background efficiency

Ensure the application performs minimal work when nothing changes.

Distinguish:

- Idle browsing.
- Paused playback.
- Minimized application.
- Hidden video surface.
- Active audio playback.
- Active video playback.
- Fullscreen playback.
- Picture-in-picture playback.

Eliminate unconditional continuous repaint requests.

Use egui repaint scheduling, asynchronous notifications, and media render callbacks appropriately.

Suspend unnecessary background activities when hidden or inactive.

Avoid rendering invisible video surfaces where technically safe.

Respect user preferences for background playback.

Do not interrupt required audio playback, downloads, or synchronization merely because the application is minimized.

The application must wake promptly when interaction or relevant events occur.

## 5. GPU rendering optimization

Audit the complete rendering pipeline from decoded frame to displayed image.

Investigate:

- Hardware decoder output.
- Decoder surface ownership.
- GPU-to-CPU transfers.
- CPU-to-GPU uploads.
- OpenGL framebuffer rendering.
- Texture allocation and reuse.
- Texture format selection.
- GPU synchronization.
- Framebuffer recreation.
- Video scaling.
- Compositing.
- UI rendering.
- Frame presentation.

Avoid redundant GPU readbacks and uploads.

Reuse textures and framebuffers when dimensions and formats remain compatible.

Coalesce unnecessary resource recreation during rapid resizing.

Avoid expensive synchronization calls in the per-frame rendering path unless required for correctness.

Preserve OpenGL context affinity, resource ownership, and all previously established FFI safety invariants.

## 6. Hardware decoding efficiency

Investigate the actual decoder and rendering compatibility of the current machine.

Compare supported hardware decoding configurations where appropriate.

Evaluate:

- Hardware decoder utilization.
- CPU utilization.
- GPU rendering utilization.
- Shared memory bandwidth.
- Copy-back overhead.
- Decoder surface allocations.
- Frame latency.
- Dropped frames.
- Power consumption.

Investigate whether direct GPU-backed decoding can safely replace copy-back decoding in the existing integration.

Do not assume zero-copy rendering is available or compatible.

Do not replace the entire renderer simply to pursue theoretical zero-copy improvements.

Retain the most stable and efficient configuration supported by measured results.

Preserve software fallback for unsupported hardware and codecs.

## 7. Frame pacing and refresh-rate management

Optimize frame scheduling for smooth playback and responsive interaction.

Distinguish:

- Video source frame rate.
- Display refresh rate.
- UI animation refresh rate.
- Actual presented frame rate.

Avoid rendering duplicate video frames unnecessarily.

Support high-refresh-rate displays during active UI interaction without forcing continuous high-refresh rendering while idle.

Ensure smooth playback of 24, 30, and 60 FPS content.

Measure frame-time distributions, including median, p95, and p99 frame times.

Investigate frame pacing problems instead of relying exclusively on average FPS.

Do not introduce motion interpolation or expensive post-processing by default.

## 8. RAM optimization

Audit all significant memory consumers:

- Application state.
- Video decoder surfaces.
- libmpv demuxer cache.
- Custom streaming buffers.
- Network response bodies.
- Thumbnail textures.
- Decoded images.
- JSON responses.
- Comments and recommendations.
- Navigation history.
- Background tasks.
- Logs and diagnostics.

Introduce explicit memory budgets where appropriate.

Avoid retaining raw network responses after parsing unless required.

Avoid retaining multiple unnecessary copies of large data structures.

Review buffer capacities retained after playback or navigation.

Release media-specific resources when no longer required.

Do not aggressively free reusable memory if doing so causes excessive allocation churn or worsens responsiveness.

Distinguish allocator-retained memory from genuine memory leaks.

## 9. Thumbnail and image optimization

Audit the existing thumbnail pipeline.

Implement or improve:

- Request deduplication.
- Prioritized loading of visible thumbnails.
- Cancellation of outdated requests.
- Display-sized image decoding where supported.
- Appropriate image resizing.
- Byte-budgeted memory caching.
- Texture reuse where appropriate.
- Bounded concurrent decoding.
- Efficient eviction.
- Placeholder rendering.

Avoid decoding or uploading unnecessarily large thumbnails.

Avoid retaining both decoded CPU images and GPU textures longer than required.

Do not fetch thumbnails for large numbers of invisible items.

Study the local ytm-rs image-loading and caching architecture.

Keep persistent disk caching and database integration for Phase 5 unless already implemented.

## 10. UI rendering efficiency

Optimize the existing interface without redesigning it.

Evaluate:

- Virtualized scrolling.
- Rendering only visible feed items.
- Rendering only visible comments.
- Responsive video grids.
- Layout recalculation.
- Repeated text measurement.
- Font rendering.
- Widget creation overhead.
- Animation scheduling.

Preserve scroll positions and stable widget identities.

Ensure large feeds and comment sections remain responsive.

Do not introduce heavy UI dependencies or excessive custom abstractions.

Prepare the rendering architecture for the later native UI/UX overhaul.

## 11. Startup optimization

Profile the complete application startup sequence.

Measure the time required for:

- Process initialization.
- Configuration loading.
- Window creation.
- First interactive UI frame.
- libmpv initialization.
- Credential retrieval.
- Initial network requests.
- Font loading.
- Image subsystem initialization.

Evaluate lazy initialization of components that are not immediately required.

Do not initialize the full playback engine at startup if deferring it produces a meaningful benefit without unacceptable first-playback latency.

Do not block initial UI rendering on network requests.

Keep essential security validation in the startup path.

Measure cold and warm startup separately.

Report both time to interactive UI and time to first playable video.

## 12. Background task and thread management

Audit Tokio runtime configuration and application worker threads.

Investigate:

- Excessive worker counts.
- Unnecessary spawned tasks.
- Blocking work on asynchronous workers.
- Long-lived idle tasks.
- Duplicate network operations.
- Cancellation responsiveness.
- Task cleanup.
- Thread lifetime.
- Channel capacity.
- Queue growth.

Use bounded queues and controlled concurrency.

Select worker counts based on workload and actual hardware measurements.

Do not blindly maximize the number of threads.

Ensure all tasks and worker resources shut down correctly.

## 13. Battery and power optimization

Prioritize efficiency on laptops.

Investigate:

- Hardware decoding efficiency.
- CPU wake-ups.
- Display refresh behavior.
- GPU rendering frequency.
- Background polling.
- Network prefetching.
- Memory bandwidth.
- Unnecessary disk activity.
- Software decoding fallback.

Implement sensible performance profiles where justified:

- Balanced.
- Battery saver.
- Maximum performance.

Battery saver may prefer efficient codecs, reduced prefetching, lower optional UI animation rates, and appropriate automatic quality limits.

Explicit user-selected playback quality must remain respected.

Avoid making changes to system-wide power settings.

Use reliable power measurements where available.

Do not claim battery improvements solely because CPU utilization decreased.

## 14. Binary and distribution size

Inspect the release executable and its runtime dependencies.

Measure:

- Executable size.
- libmpv and associated library size.
- Required runtime files.
- Optional dependencies.
- Debug symbol size.
- Total installed size.

Audit unused dependencies and unnecessary Cargo features.

Evaluate release profile settings, including optimization level, LTO, codegen units, and symbol stripping.

Benchmark performance and binary size trade-offs.

Preserve useful crash diagnostics through appropriate symbol management.

Do not change panic behavior without reviewing FFI, shutdown, and error-recovery implications.

Do not use executable compression or unsafe optimization flags merely to advertise a smaller binary.

Report executable size separately from total distributable size.

## 15. Long-duration stability

Test continuous and repeated application usage.

Include:

- Extended idle sessions.
- Extended 1080p60 playback.
- Extended 4K60 playback.
- Repeated video switching.
- Repeated quality changes.
- Repeated navigation.
- Large search results.
- Large comment sections.
- Fullscreen transitions.
- Window resizing.
- Minimize and restore.
- Network interruptions.
- Repeated account login and logout using safe test procedures.

Track memory, thread count, handle count, GPU resources, and background tasks over time.

Identify leaks, retained resources, uncontrolled cache growth, and performance degradation.

Report actual test durations.

Do not claim long-duration stability unless corresponding tests were performed.

## 16. Comparative benchmarks

Compare equivalent workloads against:

1. The previous yt-rs release.
2. The current optimized yt-rs build.
3. Conventional browser-based YouTube playback where a fair comparison is possible.

Optionally compare idle application overhead with the locally available ytm-rs reference, while acknowledging that audio and video workloads are fundamentally different.

Control:

- Video source.
- Resolution.
- Codec.
- Frame rate.
- Playback speed.
- Display brightness.
- Display refresh rate.
- Power profile.
- Network conditions.
- Hardware acceleration.
- Browser extensions.
- Background processes.

Measure total relevant process resource consumption, not just the browser's main process.

Run repeated measurements and report variability.

Do not selectively report favorable benchmark runs.

## 17. Performance acceptance criteria

Use the following as aspirational targets, not reasons to fabricate results or sacrifice functionality:

- Idle RAM below approximately 100 MB.
- Idle CPU utilization below approximately 0.5%.
- Minimal CPU activity when paused or inactive.
- Cold startup approaching one second or less.
- Smooth hardware-accelerated 1080p60 and 4K60 playback.
- Near-zero steady-state dropped frames under suitable conditions.
- No unbounded memory growth.
- Responsive scrolling through large feeds.
- Lower resource consumption than equivalent browser playback where achievable.

If a target is not achievable with the current architecture, document the actual bottleneck, supporting measurements, and proposed alternatives.

## 18. Engineering constraints

- Preserve every existing functional feature.
- Retain the modular architecture.
- Preserve previous security fixes.
- Preserve playback and networking reliability.
- Retain the existing technology stack unless a separately justified architectural decision is approved.
- Avoid unnecessary dependencies.
- Avoid speculative abstractions.
- Keep modules small and cohesive.
- Do not reduce video quality to artificially improve benchmarks.
- Do not hide memory consumption in external processes.
- Do not remove features to reduce executable size.
- Do not redesign the UI.
- Implement optimizations incrementally.
- Retain only changes with demonstrated benefits or clear correctness improvements.

## 19. Verification

Run all required formatting, compilation, linting, unit tests, integration tests, release builds, and applicable runtime checks.

Verify that optimized builds preserve:

- Video playback.
- Audio quality.
- Hardware decoding.
- Seeking.
- Quality selection.
- Adaptive streaming.
- Subtitles.
- Authentication.
- Navigation.
- Search.
- Existing UI functionality.

Document any performance trade-offs.

Never fabricate measurements, test outcomes, or runtime verification.

## 20. Completion report

Update the relevant project documentation.

Provide:

- Identified performance bottlenecks.
- Profiling methodology.
- Implemented optimizations.
- Rejected optimizations and reasons.
- Before-and-after measurements.
- CPU, RAM, GPU, and shared-memory comparisons.
- Startup measurements.
- Binary and installed size.
- Power measurements where available.
- Long-duration stability results.
- Regression test results.
- Remaining bottlenecks.
- Hardware and platform limitations.

Store reproducible benchmark scripts and sanitized results inside yt-rs.

Recommend the Phase 5 persistent storage and caching architecture.

Do not proceed to Phase 5 automatically.
````

### Work Done & Verified Outcomes

- **Verdict:** `PARTIAL — Host Anti-Bot Block on Live /player` (`0` Clippy warnings, `57 passed; 0 failed` tests, `fat` LTO release `yt-rs.exe` `11,068,416` B + `2.86 MB` `yt_rs.pdb`).
- **Startup, Runtime & Idle Efficiency (`src/backend.rs`, `src/mpv/player.rs`, `src/render/gl_video.rs`, `src/diagnostics.rs`):** Bounded Tokio runtime (`2` workers / `4` blocking; `current_thread` for `--probe`), cached `YT_*` env vars via `OnceLock`, deferred `MpvPlayer`/GL FBO/audio device init off Home & Search (`FirstUiMs = 3–4 ms`), gated GL rendering & wakeups on visibility/minimize, debounced small resize FBO reallocs (`80 ms`), and eliminated idle/paused polling (`0 Hz`).
- **CPU, Memory, Power, Thumbnails & UI (`src/app/`, `src/thumbs.rs`, `src/streams/net.rs`, `src/ui/`, `Cargo.toml`):** Replaced per-frame `PlaybackStatus::clone()` with dirty-tracked `sync_status_into()`, cached watch variants/tracks, made `active_caption()` `O(log N)`, added `PowerMode`, upgraded `ThumbCache` (`24 MiB` byte-LRU, `6 MiB` minimized trim, `Semaphore(8)`, `16 MiB` `ImageReader` cap, quantized `<=640x360` downscaling), virtualized grids & related lists (`ScrollArea::show_rows`) + height-cached comment culling, and enabled `fat` LTO (`-9.94%` exe size).
- **Measured Gains & Honest Blocker:** Cut `idle_home` Peak WS `151.5 -> 122.4 MiB`, Private `152.0 -> 114.9 MiB`, Threads `54 -> 25`, GPU Local `52.2 -> 36.1 MiB`, and UI median frame `0.36 -> 0.18 ms`. Live Phase 4 `/player` playback re-benchmarking was blocked at that time on the host IP by YouTube's anonymous `LOGIN_REQUIRED` anti-bot gate and was explicitly reported as blocked rather than fabricated.

---

## Phase 5 — Persistent Storage, Local Library and Intelligent Caching

### Original Prompt (As-Is)

````markdown
# Phase 5 — Persistent Storage, Local Library and Intelligent Caching

Act as a senior Rust software engineer, database architect, and desktop application performance engineer.

Continue developing yt-rs from its current state.

The complete parent ytm-rs project is available locally as a read-only reference. All development, modifications, builds, tests, and documentation must remain inside yt-rs.

The objective is to introduce reliable, lightweight, privacy-conscious persistent storage and intelligent caching without compromising startup time, playback performance, memory efficiency, or application responsiveness.

The complete UI/UX redesign is reserved for Phase 9. Implement only the functional UI necessary to access and test Phase 5 features.

## 1. Preparation

- Read existing project documentation.
- Verify Phase 4 completion and its performance baseline.
- Inspect the current storage, settings, authentication, thumbnail, and application state implementations.
- Study relevant local ytm-rs storage and caching implementations.
- Identify functionality that already exists.
- Avoid duplicating existing storage or caching systems.

Preserve all previous architectural, security, playback, networking, and performance improvements.

## 2. Local database architecture

Introduce SQLite for structured persistent data where appropriate.

Prefer rusqlite unless the current implementation already provides a suitable database solution.

Evaluate bundled SQLite for reliable distribution across supported platforms.

Do not introduce an ORM, external database server, or unnecessary database framework.

Implement:

- Versioned database schema.
- Transactional migrations.
- Foreign-key constraints.
- Appropriate indexes.
- Parameterized SQL queries.
- Atomic operations.
- Bounded database requests.
- Reliable database initialization.
- Graceful shutdown.
- Database integrity checks when appropriate.
- Migration failure recovery.

Evaluate WAL mode, busy timeouts, checkpoint behavior, and durability settings according to actual application requirements.

Do not sacrifice user-data durability for insignificant performance improvements.

## 3. Database worker and application integration

Keep blocking SQLite operations away from the UI thread and asynchronous runtime workers.

Prefer a dedicated database worker with typed requests and responses unless profiling demonstrates a better approach.

Support:

- Bounded queues.
- Batched writes.
- Transaction-based bulk operations.
- Efficient reads.
- Request cancellation where applicable.
- Background maintenance.
- Graceful shutdown and pending-write handling.
- Structured database errors.

Prevent outdated responses from modifying the wrong profile or application state.

Avoid creating a separate database connection for every operation.

Do not introduce unnecessary abstraction layers.

## 4. Application data directories

Use appropriate platform-specific user data, cache, and configuration directories.

Separate:

- Persistent user data.
- Configuration.
- Disposable caches.
- Diagnostic logs.
- Temporary files.
- Backups.

Do not store mutable application data beside the executable by default.

Support an explicit portable mode only if it can be implemented safely and consistently.

Ensure ordinary application updates do not delete existing user data.

Never write application data into the parent ytm-rs reference directory.

## 5. Persistent application settings

Persist relevant existing settings, including:

- Volume and mute state.
- Playback speed.
- Quality preference.
- Maximum automatic resolution.
- Preferred codec.
- Hardware decoding preference.
- Audio language.
- Subtitle preferences.
- SponsorBlock configuration.
- Buffering profile.
- Performance profile.
- Background playback preference.
- Window size and position.
- Maximized state.
- Sidebar visibility where applicable.
- Existing theme preferences.
- Other existing user-configurable options.

Distinguish global settings from profile-specific settings.

Validate settings before applying them.

Handle missing, invalid, and outdated values safely.

Use debounced or batched writes instead of writing to disk on every frame or slider movement.

Persist window geometry safely across changes in monitor configuration and DPI.

Do not redesign settings screens during this phase.

## 6. Local watch history

Implement persistent local watch history that works without Google authentication.

Store appropriate information:

- Video ID.
- Channel ID.
- Video title.
- Channel name.
- Thumbnail reference.
- Duration.
- Last watched timestamp.
- Playback position.
- Watch progress.
- Completion status.
- Associated profile.

Use clear rules to determine when a video should be added to history.

Do not mark every accidental video click as a completed watch.

Support:

- Recent history.
- History search.
- Chronological ordering.
- Pagination.
- Individual entry deletion.
- Date-range deletion.
- Complete history clearing.
- Optional history retention limits.
- Disabling history recording.

Preserve the distinction between local history and Google account history.

Do not silently synchronize local history with YouTube.

## 7. Resume playback

Implement reliable playback-position persistence.

Restore the last valid playback position when reopening a previously watched video.

Save progress at sensible intervals and important lifecycle events:

- Pause.
- Video change.
- Playback stop.
- Application shutdown.
- Other appropriate playback transitions.

Do not write progress to the database for every rendered frame.

Avoid saving inaccurate positions during unresolved seeks or media initialization.

Handle:

- Completed videos.
- Changed video durations.
- Deleted or unavailable videos.
- Live and non-seekable streams.
- Repeated video switching.
- Unexpected application termination.
- Multiple profiles.
- Quality changes.

Define configurable resume and completion thresholds.

Allow users to disable automatic resumption or restart a video from the beginning.

Ensure the resume feature integrates correctly with the existing event-driven playback state machine.

## 8. Local subscriptions

Implement subscriptions that do not require a Google account.

Store stable channel identifiers and relevant channel metadata.

Support:

- Subscribe.
- Unsubscribe.
- Subscription listing.
- Channel search within subscriptions.
- Alphabetical and chronological sorting.
- Subscription feed integration.
- Manual refresh.
- Controlled background refresh where supported.
- Import and export.
- Optional subscription groups.

Deduplicate subscriptions using stable channel IDs.

Avoid aggressive polling of every subscribed channel.

Bound refresh concurrency and API request rates.

Preserve cached subscription information when network requests fail.

Clearly distinguish local subscriptions from authenticated YouTube subscriptions.

Do not modify a user's Google account subscriptions without explicit user intent.

## 9. Local playlists

Implement persistent user-managed playlists.

Support:

- Creating playlists.
- Renaming playlists.
- Deleting playlists.
- Adding and removing videos.
- Reordering videos.
- Moving or copying videos between playlists.
- Searching playlist contents.
- Playing playlists.
- Adding playlists to the playback queue.
- Import and export.

Use transactional updates for playlist reordering and bulk changes.

Define duplicate-entry behavior explicitly.

Handle unavailable or deleted videos gracefully.

Do not remove a playlist entry merely because its video metadata cannot currently be fetched.

Keep playlist membership independent of the disposable metadata cache.

## 10. Watch Later and Favorites

Provide built-in local collections for:

- Watch Later.
- Favorites or locally liked videos.

Reuse the playlist or collection infrastructure where appropriate.

Avoid maintaining duplicate implementations of fundamentally identical collection operations.

Support adding and removing videos directly from relevant existing screens.

Persist collection membership across restarts.

Clearly distinguish local favorites from actual authenticated YouTube likes.

Do not silently send Google account mutations when interacting with local collections.

## 11. Search history

Implement local search history with:

- Recently searched terms.
- Deduplication.
- Recency ordering.
- Individual deletion.
- Complete clearing.
- Configurable history limits.
- Optional disabling.

Use efficient local lookup for recent search suggestions.

Do not treat cached local searches as live YouTube suggestions.

Respect private-session mode.

Avoid recording unnecessary sensitive search information.

## 12. Local profile management

Introduce independent local profiles where appropriate.

Each profile should have isolated:

- Watch history.
- Playback resume state.
- Local subscriptions.
- Playlists.
- Favorites.
- Search history.
- Relevant user settings.

Keep application-global settings separate.

Treat a local profile and an authenticated Google account as different concepts.

Ensure profile switching cannot expose another profile's private data.

Use the previously established request-generation architecture to reject stale profile-specific responses.

Do not store raw authentication credentials in the profile database.

Provide safe profile creation, renaming, switching, and deletion.

Require confirmation before permanently deleting user data.

## 13. Thumbnail and image caching

Extend the existing thumbnail cache into a coordinated memory and disk cache.

Implement:

- Memory-budgeted image caching.
- Disk-budgeted image caching.
- Stable cache keys.
- Request deduplication.
- Atomic file writes.
- Cache expiration.
- Appropriate eviction.
- Corruption detection.
- Missing-file recovery.
- Visible-item prioritization.
- Background cache maintenance.

Store compressed image data on disk where practical.

Decode images at suitable display sizes.

Avoid retaining unnecessary duplicate CPU images and GPU textures.

Support thumbnails, channel avatars, and other existing image types.

Use safe filenames derived from validated identifiers or hashes.

Prevent path traversal through remote filenames or cache keys.

Respect applicable HTTP cache directives and content-storage restrictions.

Preserve the Phase 4 image pipeline optimizations.

## 14. Metadata caching

Introduce a bounded cache for appropriate video and channel metadata.

Potential cacheable data includes:

- Video titles.
- Channel names.
- Thumbnails.
- Durations.
- Channel metadata.
- Descriptions.
- Chapters.
- Public feed information.
- Public search results where appropriate.

Define separate expiration and refresh policies for each data category.

Distinguish relatively stable metadata from rapidly changing information such as live status, subscriber counts, views, and personalized recommendations.

Implement stale-while-revalidate behavior only where appropriate.

Display cached information promptly and refresh it in the background when permitted.

Handle upstream schema changes and unavailable content gracefully.

Do not persist signed media URLs, authentication headers, session cookies, playback tokens, or other sensitive temporary information.

Do not indiscriminately store entire raw YouTube API responses.

Scope account-dependent information to the correct account or profile, or avoid persistent caching of it.

## 15. Cache eviction and storage management

Provide explicit memory and disk budgets.

Support sensible configurable disk-cache limits.

Use appropriate LRU, TTL, or combined eviction policies.

Track:

- Cache size.
- Entry count.
- Last access.
- Creation time.
- Expiration.
- Cache hits and misses.

Avoid updating persistent access timestamps on every individual cache read if batching is sufficient.

Run maintenance outside the rendering path.

Ensure cache cleanup cannot delete persistent user data.

Handle interrupted writes, orphaned files, missing files, corrupt entries, and partially completed cleanup.

Provide a clear-cache operation that does not remove:

- History.
- Playlists.
- Subscriptions.
- Profiles.
- Settings.
- Credentials.

Do not persist video media by default.

Keep temporary streaming data separate from the persistent image and metadata cache.

## 16. Offline library behavior

Allow users to access available local information when the network is unavailable.

Support offline viewing of:

- Local playlists.
- Watch history.
- Local subscriptions.
- Favorites.
- Watch Later.
- Cached video metadata.
- Cached thumbnails.
- Application settings.

Clearly indicate when displayed information may be outdated.

Do not imply that cached metadata makes the actual video available offline.

Handle unavailable playback gracefully.

Restore normal networking when connectivity returns.

Do not implement persistent video downloading or unrelated offline media functionality during this phase.

## 17. Import and export

Implement a versioned, documented, portable user-data format.

Support appropriate JSON or CSV imports and exports for:

- Subscriptions.
- Playlists.
- History.
- Favorites.
- Watch Later.
- Relevant settings.

Investigate compatibility with existing local ytm-rs and FreeTube export formats where useful.

Support relevant Google Takeout data formats only after inspecting their actual structure.

Do not assume different applications share identical export formats.

Validate imported data.

Apply input-size limits.

Deduplicate entries.

Handle malformed files and unsupported format versions.

Perform imports transactionally where practical.

Provide a clear import summary.

Never include authentication cookies, credentials, signed URLs, or sensitive tokens in ordinary exports.

## 18. Backup and recovery

Implement reliable backup and restoration for persistent user data.

Use SQLite's supported backup mechanisms rather than blindly copying an active database file.

Support:

- Manual backups.
- Safe restoration.
- Versioned backup metadata.
- Backup integrity validation.
- Pre-migration backups where appropriate.
- Configurable backup retention.
- Recovery from failed migrations.

Evaluate optional automatic backups based on actual need.

Avoid frequent full-database copying.

Prevent uncontrolled backup storage growth.

Do not overwrite a healthy database with an invalid backup.

Protect backup files using appropriate filesystem permissions.

Clearly warn that backups may contain private viewing and search history.

## 19. Privacy and credential isolation

Preserve OS-backed secure credential storage.

Never place authentication secrets in the normal SQLite database, disk cache, or export files.

Implement privacy controls for:

- Watch history.
- Search history.
- Playback resumption.
- Cached account-dependent data.
- Profile deletion.
- Clearing local data.
- Private browsing sessions.

Private sessions must not write browsing, search, or playback activity to persistent user data.

Review indirect persistence through logs, thumbnail caches, metadata caches, backups, and diagnostic systems.

Distinguish ordinary cache clearing from permanent data deletion.

Do not claim forensic secure deletion unless it is actually supported and verified.

Document storage limitations and privacy guarantees accurately.

## 20. Functional UI integration

Add only the necessary functional interface for:

- History.
- Local subscriptions.
- Playlists.
- Favorites.
- Watch Later.
- Profile selection.
- Storage settings.
- Cache management.
- Import and export.
- Backup and restoration.
- Privacy settings.

Reuse the existing UI components and visual style.

Ensure large local collections use efficient pagination or virtualized scrolling.

Do not implement the complete visual overhaul, custom animation system, or premium UI redesign.

All major visual changes remain reserved for Phase 9.

## 21. Testing

Add targeted tests for:

- Initial database creation.
- Schema migrations.
- Migration rollback.
- Transaction failures.
- Concurrent database requests.
- Invalid settings.
- Watch-history persistence.
- Playback-position restoration.
- Profile isolation.
- Subscription deduplication.
- Playlist ordering.
- Import validation.
- Export consistency.
- Backup and restore.
- Corrupt databases.
- Cache eviction.
- Cache expiration.
- Corrupt cached images.
- Interrupted cache writes.
- Offline library browsing.
- Private-session isolation.
- Unexpected application termination.
- Disk-full conditions where practical.

Use temporary databases and deterministic test fixtures.

Never modify actual user data during automated tests.

## 22. Performance verification

Compare Phase 5 performance with the established Phase 4 baseline.

Measure:

- Cold and warm startup.
- Database initialization time.
- Settings load time.
- Local history query latency.
- Large playlist loading time.
- Thumbnail cache hit rate.
- Cached navigation latency.
- Disk usage.
- Database size.
- Idle CPU usage.
- RAM consumption.
- Background disk activity.
- Write frequency.
- UI responsiveness.
- Playback performance.

Test realistic libraries containing thousands of history entries, subscriptions, and playlist items.

Avoid loading the entire database into application memory.

Use appropriate indexes and bounded queries.

Ensure cache maintenance and database writes do not interrupt video playback.

Do not sacrifice data durability merely to produce favorable benchmark results.

## 23. Engineering constraints

- Preserve the existing technology stack.
- Preserve all previously implemented features.
- Maintain small, dedicated, cohesive modules.
- Introduce only justified dependencies.
- Preserve previous security fixes.
- Preserve Phase 4 resource optimizations.
- Avoid blocking the UI thread.
- Avoid unnecessary database frameworks.
- Keep cache data separate from persistent user data.
- Keep authentication credentials separate from ordinary storage.
- Do not blindly copy local ytm-rs implementations.
- Do not redesign the UI.
- Do not introduce unrelated YouTube features.
- Do not proceed to subsequent development phases automatically.

## 24. Final verification

Run all required project formatting, compilation, linting, testing, integration testing, and release-build commands.

Perform actual runtime verification.

Verify that all persistent data survives application restarts.

Verify that clearing caches does not delete user data.

Verify profile isolation and private browsing behavior.

Verify the existing playback engine remains functional and performance has not materially regressed.

Never fabricate tests, benchmarks, or verification results.

## 25. Completion report

Update all relevant project documentation.

Report:

- Final database schema.
- Module responsibilities.
- Storage directory structure.
- Persistence policies.
- Database migration strategy.
- Cache architecture.
- Memory and disk budgets.
- Profile isolation model.
- Privacy guarantees and limitations.
- Supported import and export formats.
- Backup and recovery behavior.
- Actual test results.
- Before-and-after performance measurements.
- Remaining limitations and technical debt.

Recommend the Phase 6 YouTube Feature Expansion plan.

Do not proceed to Phase 6 automatically.
````

### Work Done & Verified Outcomes

- **Verdict:** `PASS` for Storage Architecture, Local Library, Sign-In Playback & Resume Persistence (`0` Clippy warnings, `74 passed; 0 failed` tests, release `yt-rs.exe` `14,268,928` B; completed in collaboration after Step 5 handoff: core SQLite schema/worker/repo/cache/backup/portability/app persistence built here, Library/Storage UI + Step 7 + signed-in follow-up completed by the intermediate Codex agent).
- **SQLite Library & Cache Architecture (`src/storage/{schema,worker,repo_library,disk_cache,backup,portability,global,dirs,models}.rs`, `rusqlite 0.44` bundled+backup):** Added versioned `library.db` (`v1`, `synchronous=FULL`) and `cache.db` (`v1`, `synchronous=OFF`) on a dedicated 256-slot worker thread (`WAL`, FK enforcement, transactional migrations + pre-migration snapshots, corruption quarantine), separate OS data/config/cache/backup/log roots, portable mode support, and private-session write suppression.
- **Persistent User Library & Controls (`src/app/library.rs`, `src/ui/library_views.rs`, `yt-rs/STORAGE.md`):** Delivered debounced settings, local watch history & auto-resume (`>=5s`, `90%`/`<=15s` completion), local subscriptions (bounded `<=50` channels @ `<=3` concurrent refresh), custom playlists / Watch Later / Favorites, search history, multi-profile isolation with generation guards, `64 MiB` disk thumbnail LRU + metadata/feed TTL cache, `yt-rs-library` JSON / ytm-rs / FreeTube / Takeout / CSV import-export, and confirmed `.ytdb` backups.
- **Verified Outcomes:** Verified 12,000-history/playlist + 3,000-subscription fixture (`0.303 ms` history p50, `1.246 ms` playlist page p50 at offset `11,000`) and signed-in 4K/1080p runtime resume persistence (`26.43 s` saved in SQLite), noting sustained 60 fps and intermittent CDN 403s stayed open for follow-up.

---

## Phase 6 — Comprehensive YouTube Feature Expansion

### Original Prompt (As-Is)

````markdown
# Phase 6 — Comprehensive YouTube Feature Expansion

Act as a senior Rust software engineer, YouTube API integration specialist, and native desktop application architect.

Continue developing yt-rs from its current state.

The complete parent ytm-rs project is available locally as a read-only reference. All development, modifications, builds, tests, and documentation must remain inside yt-rs.

The objective is to make yt-rs a feature-rich, lightweight, reliable YouTube desktop client suitable for everyday use while preserving the performance, security, modular architecture, and playback improvements established in previous phases.

The complete UI/UX redesign is reserved for Phase 9. Implement only the functional interfaces necessary for new features.

## 1. Preparation and feature audit

- Read all relevant project documentation.
- Verify completion of previous phases.
- Inspect the current implementation.
- Study relevant features in the local ytm-rs reference.
- Create a feature matrix identifying fully implemented, partially implemented, missing, broken, and unsupported features.
- Prioritize essential functionality over experimental additions.
- Reuse existing infrastructure instead of creating duplicate implementations.

Do not assume that a feature is functional simply because a corresponding function, button, or module exists.

## 2. YouTube backend architecture

Extend the existing YouTube integration while preserving clear module boundaries.

Separate functionality for:

- Home feeds.
- Search.
- Channels.
- Recommendations.
- Playlists.
- Subscriptions.
- Comments.
- Captions.
- Transcripts.
- Account operations.
- Live streams.
- Community posts.
- External integrations.

Use typed request and response models.

Maintain consistent pagination, cancellation, error handling, request deduplication, and caching behavior.

Keep raw response parsing independent of the UI.

Account for undocumented InnerTube behavior and upstream changes.

Prefer supported interfaces where practical and do not circumvent access restrictions or authentication requirements.

## 3. Home feed

Implement or improve:

- Signed-out home browsing.
- Personalized feeds where supported by authenticated sessions.
- Topic and category filters.
- Recommended videos.
- Recent uploads.
- Trending or popular content where available.
- Shorts sections.
- Live content sections.
- Continue watching from local history.
- Subscription-based recommendations.

Allow manual refresh.

Preserve previous content when refresh fails.

Support continuation-based pagination.

Prevent duplicate videos and stale responses.

Clearly distinguish local recommendations from recommendations supplied by YouTube.

Do not invent personalized recommendations or unavailable feed categories.

## 4. Search system

Implement a complete search experience.

Support:

- Video search.
- Channel search.
- Playlist search.
- Shorts search.
- Live stream search.
- Search suggestions.
- Recent local searches.
- Search history deletion.
- Search result pagination.

Implement supported filters for:

- Upload date.
- Duration.
- Content type.
- Relevance.
- View count.
- Rating where available.
- Live content.
- Captions.
- HD and 4K content.
- Other filters actually supported by the selected backend.

Do not fabricate unsupported filter combinations.

Debounce search suggestions.

Cancel outdated search requests.

Preserve search results, filters, and scroll position during navigation.

Support opening recognized YouTube URLs directly through the search field.

## 5. Universal YouTube URL handling

Support recognized URL forms for:

- Standard watch URLs.
- Shortened video URLs.
- Shorts.
- Live videos.
- Channel IDs.
- Channel handles.
- Playlists.
- Video timestamps.
- Playlist-associated videos.

Parse URLs using a proper URL parser.

Validate identifiers and supported domains.

Handle malformed or unsupported links gracefully.

Do not execute arbitrary URLs or commands supplied through user input.

Preserve timestamp and playlist context when opening supported links.

## 6. Channel pages

Implement comprehensive channel browsing.

Display available:

- Channel name.
- Handle.
- Avatar.
- Banner.
- Description.
- Subscriber count.
- Verification status.
- Channel links.
- Relevant channel metadata.

Support available channel tabs:

- Home.
- Videos.
- Shorts.
- Live.
- Playlists.
- Community or Posts.
- About.

Support channel-specific pagination and available sorting options.

Allow users to search within a channel where supported.

Integrate Phase 5 local subscriptions.

Clearly distinguish local subscriptions from Google account subscriptions.

Do not display empty or nonfunctional tabs for unsupported channel capabilities.

## 7. Video watch page functionality

Improve the functional watch-page experience.

Display available:

- Video title.
- Channel information.
- View count.
- Upload date.
- Duration.
- Like count.
- Description.
- Hashtags.
- Chapters.
- Live status.
- Premiere status.
- Relevant restrictions.
- Related videos.

Support:

- Expandable descriptions.
- Copying video URLs.
- Copying timestamped URLs.
- Opening a video in the default browser.
- Opening the associated channel.
- Adding to local playlists.
- Adding to Watch Later.
- Adding to favorites.
- Adding to the playback queue.
- Relevant authenticated account operations.

Parse description links safely.

Do not render arbitrary remote HTML or execute embedded scripts.

## 8. Recommendations and related videos

Implement reliable related-video browsing.

Support:

- Up Next recommendations.
- Related-video pagination.
- Mixes and playlists where supported.
- Navigation between related videos.
- Adding recommendations to the queue.
- Optional autoplay.

Avoid duplicate recommendations.

Prevent recommendation responses from previous videos appearing on the current watch page.

Do not block initial video playback while loading recommendations.

Do not preload unrelated video media by default.

Integrate cached metadata where appropriate.

## 9. Playback queue

Build or improve a dedicated playback queue using the Phase 2 playback lifecycle.

Support:

- Add to queue.
- Play next.
- Remove from queue.
- Reorder entries.
- Clear queue.
- Play selected entry.
- Previous and next.
- Shuffle.
- Repeat one.
- Repeat all.
- Optional queue persistence.
- Restoring a previous queue.
- Adding playlists to the queue.

Distinguish manually queued content from automatically generated recommendations.

Preserve playback state when editing the queue.

Do not interrupt the current video unnecessarily.

Handle unavailable queue entries gracefully.

Ensure repeated playback events cannot accidentally advance multiple queue entries.

## 10. Autoplay

Implement configurable autoplay behavior.

Supported policies should include:

- Disabled.
- Continue through the current playlist.
- Continue through the manual queue.
- Continue with a related recommendation.

Trigger autoplay only after a valid playback-completion event.

Do not trigger autoplay when playback stops because of:

- User cancellation.
- Navigation.
- Quality switching.
- Decoder failure.
- Network recovery.
- Application shutdown.

Prevent autoplay loops involving unavailable videos.

Respect user preferences and private-session behavior.

## 11. YouTube playlist browsing

Extend Phase 5 local playlists with remote YouTube playlist support.

Display available:

- Playlist title.
- Owner.
- Description.
- Thumbnail.
- Video count.
- Visibility where applicable.
- Playlist entries.
- Video availability.

Support:

- Continuation-based pagination.
- Playing an entire playlist.
- Playing from a selected item.
- Shuffle.
- Adding playlist entries to the queue.
- Importing remote playlists into local collections.
- Opening the original playlist.
- Refreshing remote playlist metadata.

Preserve playlist order.

Handle deleted, private, unavailable, and duplicate entries.

Keep remote playlist data and local playlist membership conceptually separate.

## 12. Comments and replies

Implement a comprehensive comment system.

Support available:

- Top comments.
- Newest comments.
- Comment pagination.
- Nested replies.
- Reply pagination.
- Author information.
- Author avatars.
- Like counts.
- Published timestamps.
- Pinned comments.
- Creator hearts.
- Edited indicators.

Allow timestamped comments to seek the current video.

Support expandable long comments and safely parsed links.

Use virtualized or bounded rendering for large comment sections.

Do not load all replies automatically.

Where secure authenticated support exists, evaluate:

- Posting comments.
- Replying.
- Editing the user's comments.
- Deleting the user's comments.
- Liking comments.

Never claim an account mutation succeeded until the backend confirms it.

Do not fabricate engagement information.

## 13. Chapters

Implement reliable video chapter support.

Use actual chapter metadata where available.

Consider extracting clearly formatted timestamped chapter lists from descriptions when official chapter information is unavailable.

Support:

- Chapter listing.
- Chapter navigation.
- Previous and next chapter.
- Current chapter identification.
- Chapter markers on the seek bar.
- Chapter-aware playback position.

Validate timestamps against media duration.

Reject malformed, overlapping, or invalid chapter definitions.

Do not represent inferred chapters as official YouTube chapters.

Do not introduce expensive timeline rendering.

## 14. Subtitles and transcripts

Improve existing subtitle support.

Support available:

- Manually provided subtitles.
- Automatically generated captions.
- Multiple languages.
- Translated captions where supported.
- Subtitle language preferences.
- Subtitle enable and disable.
- Subtitle size.
- Subtitle positioning.
- Subtitle appearance.

Implement a transcript viewer with:

- Timestamped transcript entries.
- Transcript search.
- Click-to-seek.
- Current transcript entry highlighting.
- Automatic transcript scrolling.
- Copying selected transcript text where permitted.

Keep transcript processing independent of the UI.

Handle unavailable captions and malformed subtitle responses gracefully.

Do not introduce speech-recognition or AI transcription models during this phase.

## 15. Audio language integration

Expose Phase 2 audio-track capabilities through the YouTube metadata layer.

Support available:

- Original audio.
- Alternative language tracks.
- Dubbed audio.
- Descriptive audio where provided.

Display meaningful language and track labels.

Respect preferred audio language settings.

Preserve audio selection during compatible quality changes and recovery.

Do not silently replace the original audio with a dubbed track unless user preferences justify it.

## 16. Subscription feed

Integrate the Phase 5 local subscription database with channel and feed functionality.

Support:

- Recent uploads from subscribed channels.
- Video and Shorts filtering.
- Live content indicators.
- Channel-based filtering.
- Manual refresh.
- Cached feed browsing.
- Watched and unwatched indicators.

Use bounded refresh concurrency.

Avoid polling every channel unnecessarily.

Preserve existing feed content during partial refresh failures.

Clearly identify locally generated subscription feeds versus authenticated YouTube subscription feeds.

Avoid inventing a complete chronological feed when only partial channel data is available.

## 17. Google account integration

Improve account-dependent functionality only where secure and technically supported.

Evaluate access to:

- Authenticated home feed.
- Subscriptions.
- Account playlists.
- Liked videos.
- Watch Later.
- Account history.
- Other accessible library features.

Where permitted, support explicit user-initiated:

- Subscribe and unsubscribe.
- Like and unlike.
- Playlist creation and editing.
- Adding or removing playlist entries.
- Other supported account operations.

Preserve Phase 1 authentication and credential security.

Do not weaken security protections to implement missing features.

Do not extract additional sensitive credentials unnecessarily.

Do not confuse local state with confirmed remote account state.

Use optimistic updates only with reliable rollback and reconciliation.

If an operation is unsupported, restricted, or unreliable, document it and disable the corresponding control instead of presenting fake functionality.

Signed-out use must remain fully functional.

## 18. Live streams and premieres

Implement appropriate support for live media through existing libmpv capabilities.

Handle:

- Currently live videos.
- Upcoming live streams.
- Scheduled premieres.
- Completed live streams.
- Live playback.
- Live-edge navigation.
- DVR seeking where available.
- Non-seekable live streams.
- Live stream termination.
- Temporary live stream interruption.

Display reliable live status.

Distinguish scheduled content from currently playable content.

Do not force finite-file buffering strategies onto incompatible live formats.

Reuse Phase 2 and Phase 3 playback and networking architecture.

Implement read-only live chat only if a reliable and permitted implementation is available.

Live chat posting is optional and must preserve authentication safety.

## 19. Shorts support

Implement functional support for Shorts without recreating the entire mobile Shorts experience.

Support:

- Opening Shorts URLs.
- Playing vertical video correctly.
- Browsing Shorts from channels and available feeds.
- Appropriate looping behavior.
- Captions.
- Comments.
- Audio controls.
- Sharing.
- Local favorites.
- Watch Later.

Keep Shorts browsing separate from ordinary video browsing where useful.

Avoid unlimited aggressive prefetching.

Do not create multiple active playback engines for adjacent Shorts.

Reserve advanced vertical-feed animations and visual presentation for Phase 9.

## 20. Community posts

Evaluate support for channel community content.

Where reliable data is available, support:

- Text posts.
- Image posts.
- Linked videos.
- Available polls.
- Published timestamps.
- Post pagination.

Use existing image caching infrastructure.

Do not fabricate poll results, voting capability, or engagement statistics.

Account-dependent interactions are optional.

Clearly document unsupported post formats.

## 21. SponsorBlock improvements

Audit the existing SponsorBlock integration.

Improve where necessary:

- Segment fetching.
- Category configuration.
- Segment validation.
- Timeline markers.
- Manual and automatic actions.
- Per-channel exclusions.
- Undoing an automatic skip.
- Temporary skip suppression.
- Handling overlapping segments.
- Handling segment boundaries.
- Playback-speed compatibility.
- Seeking compatibility.

Respect service usage requirements, licensing, and privacy.

Make external service usage configurable.

Do not block playback when SponsorBlock is unavailable.

Keep segment processing efficient and avoid unnecessary network requests.

Only implement behavior compatible with applicable service terms.

## 22. Return YouTube Dislike

Evaluate an optional Return YouTube Dislike integration.

If implemented:

- Follow the service's API requirements.
- Respect rate limits.
- Cache results appropriately.
- Clearly label estimated dislike counts.
- Provide required attribution.
- Handle unavailable estimates.
- Keep the integration optional.

Do not present estimated dislikes as official YouTube statistics.

Do not replace actual YouTube-provided metadata with unrelated third-party values without clearly identifying the source.

Failure of the external service must not affect playback.

## 23. DeArrow integration

Evaluate optional DeArrow support for alternative titles and thumbnails.

If implemented:

- Allow users to enable or disable it.
- Preserve access to original titles and thumbnails.
- Follow service access and licensing requirements.
- Cache results appropriately.
- Handle missing community-provided alternatives.
- Respect privacy preferences.

Keep all external integration failures isolated from the core YouTube client.

Do not introduce paid service dependencies as mandatory application requirements.

## 24. Content preferences and filtering

Provide configurable local content filtering where practical.

Potential options include:

- Hide Shorts from selected feeds.
- Hide already watched videos.
- Hide upcoming streams.
- Hide selected channels.
- Hide videos matching user-defined keywords.
- Filter subscription content.
- Hide unwanted recommendation categories where possible.

Keep filtering local unless an explicitly supported account operation is requested.

Do not confuse local hiding with a confirmed YouTube Not Interested operation.

Avoid expensive filtering operations during every rendered frame.

Preserve underlying data so filtering preferences can be reversed.

## 25. Context actions

Introduce consistent reusable video and channel actions.

Depending on the content type, support:

- Play.
- Play next.
- Add to queue.
- Open channel.
- Open playlist.
- Add to Watch Later.
- Add to favorites.
- Add to playlist.
- Mark locally watched or unwatched.
- Copy link.
- Copy title.
- Copy video ID.
- Open in browser.
- Hide locally.

Centralize action handling so different pages do not contain duplicate implementations.

Ensure actions remain consistent across search, home, channels, playlists, recommendations, history, and subscriptions.

Keep visual context-menu redesign for Phase 9.

## 26. Navigation and state preservation

Improve navigation functionality without redesigning the interface.

Support:

- Back and forward navigation.
- Returning to previous search results.
- Restoring previous scroll positions.
- Preserving selected channel tabs.
- Preserving playlist positions.
- Maintaining current playback during compatible browsing operations.
- Avoiding redundant network requests.

Ensure navigation history remains bounded.

Cancel obsolete requests.

Do not retain entire page data indefinitely.

Reuse Phase 5 caching and Phase 4 virtualization.

## 27. Unified pagination infrastructure

Create or improve a reusable pagination mechanism for:

- Home feeds.
- Search results.
- Channel videos.
- Channel playlists.
- Subscription feeds.
- Recommendations.
- Comments.
- Replies.
- Remote playlists.
- Community posts.

Support continuation tokens or appropriate backend pagination identifiers.

Prevent:

- Duplicate continuation requests.
- Repeated entries.
- Infinite pagination loops.
- Stale page responses.
- Unbounded memory growth.
- Requests triggered continuously by a loading indicator.

Support retrying a failed page without discarding previously loaded content.

Keep pagination logic independent of visual components.

## 28. API resilience

Treat undocumented upstream schemas as potentially unstable.

Implement:

- Defensive response parsing.
- Optional-field handling.
- Typed error categories.
- Sanitized response fixtures.
- Parser regression tests.
- Capability detection.
- Graceful degradation.
- Appropriate fallback behavior.
- Request cancellation.
- Bounded retries.

Do not silently swallow important parsing failures.

Do not hardcode unsupported assumptions about renderer types, response layouts, or continuation structures.

Never bypass access controls, content restrictions, or rate limits.

Keep public API compatibility and applicable service policies under review.

## 29. Performance preservation

Ensure feature expansion does not undo Phase 4 optimizations.

Maintain:

- Event-driven UI rendering.
- Virtualized lists.
- Bounded memory caches.
- Controlled network concurrency.
- Request deduplication.
- Display-sized image decoding.
- Lazy loading.
- Background-task cancellation.
- Minimal idle resource consumption.

Do not fetch all page sections before showing the initial content.

Prioritize playback over nonessential metadata requests.

Avoid initializing external integrations before they are needed.

Measure resource consumption with large feeds, long playlists, and extensive comment sections.

## 30. Functional interface requirements

Provide working interfaces for all implemented features.

Every visible button or control must:

- Perform its advertised action.
- Reflect loading state.
- Reflect success or failure.
- Respect authentication requirements.
- Handle unavailable functionality.
- Avoid blocking playback.

Reuse the existing UI style and components.

Do not introduce placeholder buttons, fake counters, fabricated content, or simulated account functionality.

Do not implement the final visual redesign.

Premium styling, animations, layout refinement, and comprehensive UX polishing remain reserved for Phase 9.

## 31. Testing

Add targeted tests covering:

- URL parsing.
- Search filters.
- Search suggestions.
- Channel parsing.
- Playlist parsing.
- Feed pagination.
- Continuation deduplication.
- Recommendations.
- Queue operations.
- Autoplay transitions.
- Comment parsing.
- Reply pagination.
- Chapter parsing.
- Caption parsing.
- Transcript navigation.
- Live stream handling.
- Shorts playback.
- Local and remote state separation.
- Account mutation failures.
- External integration failures.
- Request cancellation.
- Rapid navigation.
- Profile isolation.
- Network errors.
- Upstream schema changes.

Use sanitized fixtures and mock services where appropriate.

Perform actual runtime verification of implemented features.

Do not perform unintended mutations on real Google accounts during testing.

Never fabricate verification results.

## 32. Engineering constraints

- Preserve all existing functionality.
- Preserve the existing technology stack.
- Maintain small, dedicated, cohesive modules.
- Preserve previous security and safety fixes.
- Preserve playback and streaming reliability.
- Preserve resource optimizations.
- Reuse existing persistent storage and caching.
- Introduce only justified dependencies.
- Avoid duplicate infrastructure.
- Avoid unnecessary abstractions.
- Keep the local ytm-rs reference unmodified.
- Do not introduce AI models or heavyweight services.
- Do not make Google authentication mandatory.
- Do not redesign the complete UI.
- Do not implement Phase 7 desktop integration prematurely.

## 33. Final feature audit

Create or update a feature matrix documenting each capability as:

- Implemented and runtime verified.
- Implemented but not runtime verified.
- Partially implemented.
- Unsupported by the selected backend.
- Blocked by authentication requirements.
- Blocked by technical limitations.
- Deferred.

For every incomplete feature, document the actual reason and any viable alternatives.

Do not label the application as having complete YouTube feature parity unless that claim is justified by testing.

## 34. Final verification and completion report

Run all mandatory formatting, compilation, Clippy, unit testing, integration testing, and release-build checks.

Compare resource consumption against the Phase 4 and Phase 5 baselines.

Update relevant project documentation.

Report:

- Newly implemented features.
- Improved existing features.
- Backend architecture changes.
- API capabilities and limitations.
- Signed-out versus authenticated functionality.
- External integrations.
- Performance measurements.
- Regression test results.
- Security and privacy considerations.
- Remaining unsupported features.
- Recommended Phase 7 native desktop integration plan.

Do not proceed to Phase 7 automatically.
````

### Work Done & Verified Outcomes

- **Verdict:** `PASS` (`0` Clippy warnings across all targets, `91 passed; 0 failed` tests, release `dist/yt-rs.exe` `15,844,864` B; live `verify_phase6.ps1` `browse` 8/8 & 4K60 `60.0` fps `playback` + `/c/` vanity + `/shorts/` verified; started partially by previous agent and completed/hardened here from the Phase 6 brief).
- **Universal Links, Discovery & Enrichment (`src/api/{links,models,browse_parse,discovery,media_parse,enrich,innertube}.rs`):** Added `/embed/`, `/v/`, `/e/`, `/shorts/`, `/live/`, `/c/`, `/user/`, percent-decoded Unicode `@handles`, `#t=`, and direct playlists (`PL`/`OLAK5uy_`/`UU`); HTTPS-only `sanitize_external_https_url` & CDN allowlisted `sanitize_image_url`; watch enrichment (`macroMarkersListEntity` / overlay chapters with string `startMillis` support, likes, hashtags, verified badges, `@handle`, live/premiere, `live_chat_token`, `comment_sorts`, interactive `RichToken`), comment avatars/pinned/hearted/edited flags, channel banner/about/community polls/`feedFilterChipBarRenderer`/in-channel search, `RD...` Mix links, `[Deleted video]` placeholders, `tlang` captions, `suggestqueries`, 128-entry `EnrichCache`, and `api/enrich.rs` (SponsorBlock categories/whitelist, opt-in RYD & DeArrow, Live Chat, backend-confirmed `SAPISIDHASH` `AccountActionKind`).
- **Storage v2, Queue, Filters, Shortcuts & Functional UI (`src/storage/`, `src/app/`, `src/ui/`):** Migrated `library.db` `v1 -> v2` (`playback_queue` + v2 profile columns), added SHA-1 `"search:<hex>"` offline public search fallback cache, 12-route `DiscoverySnapshot` preserving filters & scroll offset across Back/Forward, error-resilient refresh, `Vec<QueueEntry>` + `RepeatMode`/`AutoplayPolicy` + single-EOF/unavailable-skip guards, zero-alloc `CardFilter` + `UndoHideFilter`, `sb_undo_span` guard, extended shortcuts (`Alt+Left/Right`, `Shift+N/P`, `Shift+Left/Right`, `K`, `C`, `Up/Down`, `0`–`9`), functional Watch/Channel/Playlist/Queue/Library/Sub-feed UIs, and `9` new regression suites.
- **Verified Live Behavior & Documented Boundaries:** Live `home_cold`/`home_warm`/`search`/`filtered_search`/`channel @YouTube`/`vanity_c /c/LinusTechTips` (`97` videos/`9` tabs)/`long_playlist` (`300` items)/`queue` all exited `0` (`FirstUI 4–5 ms`, `0.00–0.16%` steady CPU), `4K60 AV1` `/shorts/` & `?t=35s` sustained **`60.0` fps** (`3.69%` steady CPU, `489.2 MiB` WS, `0` rebuffers). Honestly documented disabled comment write mutations (OAuth/PO-token requirement) and trailing unrecognized continuation on finite 16-item playlist `PLZHQObOWTQDPD3MizzM2xVFitgF8hE_ab` in `yt-rs/PHASE6.md` and `yt-rs/KNOWN_ISSUES.md`.

---

## Phase 7 — Native Desktop Integrations

### Original Prompt (As-Is)

````markdown
# Phase 7 — Native Desktop Integrations

Act as a senior Rust systems engineer, native desktop application developer, multimedia integration specialist, and Windows platform engineer.

Continue developing yt-rs from its current state.

Phases 0–6 have been completed according to the current development roadmap. Verify their actual implementation and regression-test status before making changes.

The complete parent ytm-rs project is available locally as a read-only reference. All development, modifications, builds, tests, and documentation must remain inside yt-rs.

The objective is to make yt-rs behave like a fully integrated native desktop multimedia application while preserving its lightweight architecture, playback quality, security, and resource efficiency.

Prioritize Windows support while maintaining sensible cross-platform boundaries.

The complete UI/UX redesign remains reserved for Phase 9.

## 1. Preparation

- Read all relevant project documentation.
- Inspect the current platform-specific functionality.
- Study the local ytm-rs media controls, tray, window management, keyboard shortcuts, notifications, and platform integration implementations.
- Identify already implemented, partially implemented, missing, and unsupported capabilities.
- Establish a clean build, test, runtime, and performance baseline.
- Inspect the exact versions of egui, eframe, libmpv, and platform libraries currently used.

Do not duplicate existing working functionality.

## 2. Platform integration architecture

Create or improve a dedicated platform integration subsystem.

Separate responsibilities for:

- System media controls.
- Native keyboard shortcuts.
- Window management.
- System tray.
- Native notifications.
- Power management.
- Single-instance handling.
- External URL handling.
- Platform-specific lifecycle events.

Keep platform-specific code isolated using appropriate conditional compilation.

Use narrow, well-defined interfaces.

Route platform events through the existing application action and playback coordination architecture.

Do not allow platform integrations to directly manipulate unrelated UI state or create independent playback state.

Avoid unnecessary traits, service locators, event buses, or speculative abstractions.

Unsupported platform capabilities must degrade gracefully.

## 3. System media controls

Implement Windows System Media Transport Controls integration using the appropriate supported desktop APIs.

Evaluate the media integration already present in the local ytm-rs reference.

Expose available:

- Video title.
- Channel name.
- Thumbnail artwork.
- Playback position.
- Media duration.
- Playing or paused state.
- Previous and next availability.
- Playback rate where supported.

Handle system commands for:

- Play.
- Pause.
- Play or pause.
- Stop.
- Next.
- Previous.
- Seek where supported.

Synchronize system media information with the authoritative playback state.

Ensure stale media events cannot affect a newer video.

Do not create an additional multimedia playback engine solely for system media integration.

Clear or disable the system media session when appropriate.

Avoid unnecessary periodic metadata updates.

Use cached artwork and asynchronous image retrieval where necessary.

Respect private-session preferences.

Evaluate equivalent MPRIS support on Linux and native media integration on macOS only where practical and testable.

## 4. Media keyboard support

Support standard hardware multimedia keys, including:

- Play and pause.
- Stop.
- Next track.
- Previous track.

Integrate with the operating system's media session mechanisms rather than unnecessarily intercepting every global key.

Ensure multimedia commands respect the existing queue and playback lifecycle.

Avoid conflicts with other media applications.

Do not intercept system-wide volume controls unnecessarily.

Handle repeated media-key events safely.

## 5. Picture-in-picture

Implement a genuinely useful native picture-in-picture window.

Requirements:

- Always-on-top option.
- Resizable window.
- Movable window.
- Aspect-ratio preservation.
- Minimal playback controls.
- Play and pause.
- Mute.
- Seek controls where appropriate.
- Return to the main player.
- Close PiP.
- Remember window position and size.
- Multi-monitor support.

Use the existing video playback engine.

Do not start a second decoder, duplicate network stream, or create a second independent audio output.

Investigate the correct multi-window OpenGL and egui integration before implementation.

Handle:

- OpenGL context affinity.
- Texture sharing limitations.
- Framebuffer ownership.
- Window creation and destruction.
- Main-window visibility.
- Render callbacks.
- Fullscreen transitions.
- Monitor changes.
- DPI changes.

Prefer transferring the active video presentation surface or sharing compatible GPU resources.

Do not introduce CPU frame readbacks or full-frame copies unless required and supported by measured results.

If the current rendering architecture cannot safely support separate native video windows, document the limitation and implement the most appropriate reliable alternative.

Do not claim an embedded mini-player is true picture-in-picture.

Keep visual styling minimal during this phase.

## 6. Mini-player coordination

Improve the existing embedded mini-player where necessary.

Distinguish:

- Main video player.
- Embedded mini-player.
- External picture-in-picture.
- Background audio.
- Fullscreen playback.

Maintain one authoritative playback state and one active decoder.

Prevent simultaneous unnecessary rendering of the same video into multiple surfaces.

Ensure seamless transitions between supported presentation modes without restarting playback.

Preserve playback position, selected quality, subtitles, volume, and playback speed.

## 7. Background playback

Support continued playback while:

- Browsing other pages.
- Minimizing the main window.
- Using picture-in-picture.
- Hiding the main window.
- Using the system tray.

Provide configurable background behavior.

Evaluate a dedicated audio-only presentation mode that avoids unnecessary invisible video rendering and, where technically supported, unnecessary video decoding and downloads.

Do not confuse hiding a video texture with actually stopping video decoding.

Ensure switching between audio-only and normal video playback preserves position and playback settings where possible.

Do not create duplicate streams.

Respect applicable content-access and service restrictions.

Measure actual resource savings.

## 8. System tray integration

Implement optional system tray support.

Provide appropriate actions for:

- Open or restore application.
- Play or pause.
- Next video.
- Previous video.
- Show picture-in-picture.
- Toggle always-on-top where applicable.
- Stop playback.
- Exit application.

Reflect actual playback state in menu actions.

Support configurable close behavior:

- Exit immediately.
- Minimize to tray.
- Ask when appropriate.

Make minimize-to-tray behavior opt-in or clearly communicated.

Do not leave a hidden process running unexpectedly.

Ensure the Exit action performs a complete application shutdown.

Release all player, network, database, media-session, graphics, and platform resources.

Do not require a system tray implementation for basic application functionality.

## 9. Windows taskbar integration

Evaluate supported Windows taskbar capabilities.

Implement useful functionality where practical:

- Playback progress indicator.
- Play and pause thumbnail buttons.
- Previous and next thumbnail buttons.
- Appropriate window title.
- Application icon.
- Taskbar visibility management.

Keep taskbar controls synchronized with the existing playback controller.

Avoid updating progress indicators every rendered frame.

Respect operating-system limitations.

Do not implement unsupported taskbar features through fragile undocumented shell hacks.

Jump Lists and installer-dependent integrations may be prepared now and finalized in Phase 8.

## 10. Keyboard shortcuts

Create a centralized, configurable shortcut system.

Provide sensible YouTube-compatible defaults.

Suggested shortcuts:

- Space or K: play or pause.
- J: seek backward 10 seconds.
- L: seek forward 10 seconds.
- Left and Right: seek backward or forward 5 seconds.
- Up and Down: volume adjustment.
- M: mute.
- F: fullscreen.
- C: captions.
- 0–9: seek to corresponding percentage.
- Home and End: beginning and end where applicable.
- Escape: exit fullscreen or dismiss the active overlay.
- Ctrl+F: focus search.
- Alt+Left: navigate backward.
- Alt+Right: navigate forward.
- Ctrl+Shift+P: toggle picture-in-picture.

Support:

- Shortcut customization.
- Conflict detection.
- Reset to defaults.
- Shortcut persistence.
- Context-specific shortcuts.
- Optional global shortcuts for selected actions.

Do not trigger playback shortcuts while the user is typing into search fields, comment fields, or other text inputs.

Avoid interfering with standard operating-system shortcuts.

Ensure key-repeat behavior is appropriate.

Do not install a global keyboard hook when ordinary application input or registered hotkeys are sufficient.

## 11. Mouse and input integration

Improve desktop mouse functionality.

Support where appropriate:

- Mouse back and forward buttons.
- Double-click video to toggle fullscreen.
- Configurable scroll-wheel volume adjustment over the player.
- Right-click context actions.
- Dragging the playback timeline.
- Dragging picture-in-picture.
- Keyboard and mouse input coexistence.

Prevent accidental actions caused by scrolling comments or other page content.

Keep gestures configurable where they may conflict with accessibility requirements.

Reserve final interaction animations for Phase 9.

## 12. Single-instance application

Implement reliable single-instance behavior.

When yt-rs is already running, a second launch should optionally forward its request to the existing instance.

Support forwarding:

- YouTube video URLs.
- Playlist URLs.
- Channel URLs.
- Timestamped video URLs.
- Application activation requests.
- Supported command-line arguments.

Use appropriate operating-system synchronization and local IPC mechanisms.

Ensure IPC is restricted to the appropriate local user.

Validate received data.

Apply message-size limits.

Do not execute arbitrary commands received through IPC.

Handle stale instance locks, crashed processes, simultaneous startup, and application shutdown.

Do not expose unnecessary localhost network ports.

Allow existing diagnostic CLI commands to function independently when required.

## 13. Command-line interface

Extend or improve the existing CLI.

Support useful commands or options for:

- Opening a YouTube URL.
- Opening a playlist.
- Opening a video at a specific timestamp.
- Adding a video to the queue.
- Starting in picture-in-picture mode.
- Starting minimized when explicitly requested.
- Starting with an existing local profile.
- Private sessions.
- Existing diagnostics.
- Version information.
- Help.

Clearly document supported arguments.

Validate every argument.

Do not interpret untrusted arguments as shell commands.

Preserve existing diagnostic and benchmark functionality.

Do not include credentials or signed media URLs in ordinary command-line usage.

## 14. Deep links and protocol handling

Evaluate registering an application-specific URL scheme such as yt-rs://.

Support opening recognized application links and forwarding them to the existing instance.

Validate all URI components and supported actions.

Reject malformed input and unexpected command-like content.

Do not register yt-rs as the default handler for all HTTPS links.

Do not modify browser defaults or hijack existing YouTube link associations.

Provide optional browser-to-application integration through explicitly supported mechanisms.

Prepare installer-dependent protocol registration for Phase 8.

Do not build a full browser extension unless separately approved.

## 15. Drag-and-drop and clipboard integration

Support opening recognized YouTube links through drag-and-drop where the platform and window framework permit it.

Handle appropriate:

- URL drops.
- Text drops.
- Supported playlist import files.
- Supported user-data import files.

Provide an explicit Paste and Open Link action.

Reuse the existing validated URL parser.

Do not continuously monitor clipboard contents.

Do not automatically read clipboard data without user interaction.

Do not open arbitrary dropped executables, scripts, or unsupported file types.

Handle invalid content safely.

## 16. Audio output integration

Expose existing libmpv audio-device capabilities through native application functionality.

Support:

- Default system audio output.
- Available audio output devices.
- Explicit device selection.
- Output device changes.
- Bluetooth audio connections.
- Audio device removal.
- Default device changes.
- Audio recovery after device disconnection.

Persist appropriate device preferences.

Avoid binding permanently to a device that is no longer available.

Handle fallback to a valid output device gracefully.

Do not introduce unnecessary custom audio processing.

Do not change the user's system-wide default audio device without explicit intent.

## 17. Native notifications

Implement optional native desktop notifications.

Useful notification categories may include:

- New uploads from subscribed channels.
- Upcoming live streams or premieres.
- Important background operation failures.
- Application update availability when the update subsystem is implemented.

Provide per-category preferences.

Do not enable intrusive notifications by default.

Avoid duplicate notifications and excessive polling.

Use the existing subscription refresh infrastructure.

Ensure notification actions open the correct application destination.

Avoid exposing sensitive viewing activity on the lock screen or in notifications when private-session settings prohibit it.

Do not add notifications for routine playback actions.

## 18. Power management

Implement appropriate operating-system power integration.

While actively displaying video, prevent unwanted display sleep where permitted and enabled.

For background audio playback, do not keep the display awake unnecessarily.

Respect explicit system sleep, lock, shutdown, and user power settings.

Release power-management requests when:

- Playback pauses or stops.
- Video ends.
- The active presentation mode changes.
- The application exits.
- The user disables the relevant setting.

Handle application errors without leaving unnecessary sleep-prevention requests active.

Integrate with existing Phase 4 performance and battery-saving profiles.

Do not modify system-wide power plans.

Do not prevent the user from manually putting the computer to sleep.

## 19. Suspend and resume handling

Handle operating-system lifecycle events, including:

- System sleep.
- System wake.
- Session lock.
- Session unlock.
- Display sleep.
- Display reconnection.
- Network reconnection.

Ensure playback resources remain valid or recover safely.

Refresh expired stream URLs when necessary using existing recovery infrastructure.

Restore the correct playback position.

Handle audio-device and graphics-context changes.

Do not automatically resume playback after system wake unless the previous playback state and user preferences justify it.

Avoid duplicate background tasks after resume.

## 20. Window management

Improve native window behavior.

Support:

- Normal window mode.
- Maximized mode.
- Fullscreen mode.
- Always-on-top option.
- Restoring previous window geometry.
- Safe minimum window size.
- Multi-monitor movement.
- DPI-aware scaling.
- Display hotplug handling.
- Restoring windows that were positioned on disconnected monitors.

Prevent windows from becoming inaccessible or appearing entirely outside the visible display area.

Handle different monitor refresh rates.

Avoid unnecessary player recreation during window resizing.

Use native window features where appropriate.

Do not implement the final custom title bar, window chrome, or visual redesign during this phase.

## 21. Drag, resize, and rendering correctness

Test native window operations against the existing OpenGL rendering pipeline.

Verify:

- Stable rendering during window movement.
- Rapid resizing.
- Maximizing and restoring.
- Fullscreen transitions.
- Moving between monitors.
- Picture-in-picture transitions.
- Changes in display DPI.
- Changes in refresh rate.
- Minimize and restore.

Ensure no graphics-resource leaks, crashes, or repeated decoder initialization.

Preserve hardware acceleration.

Do not introduce continuous repainting when all windows are idle.

## 22. Launch at startup

Evaluate an optional launch-at-login feature.

If implemented:

- Make it explicitly opt-in.
- Allow users to disable it easily.
- Respect minimized-start preferences.
- Avoid requesting administrative privileges unnecessarily.
- Use supported platform mechanisms.
- Avoid hidden background playback on startup.

Do not silently add startup entries.

Ensure uninstalling the application removes any startup registration created by it.

Installer-related cleanup may be finalized during Phase 8.

## 23. Discord Rich Presence

Evaluate optional Discord Rich Presence integration only after essential desktop features are complete.

If implemented:

- Make it disabled by default.
- Display the current video title and appropriate channel information.
- Support playback state where practical.
- Avoid exposing private-session activity.
- Clear presence when disabled or playback ends.
- Handle Discord not being installed or running.
- Avoid aggressive polling.
- Isolate external integration failures.

Do not introduce heavyweight dependencies for this optional feature.

Do not transmit sensitive viewing information without user consent.

## 24. Accessibility foundations

Establish functional accessibility requirements before Phase 9.

Ensure:

- Keyboard navigation.
- Visible keyboard focus.
- Logical tab order.
- Meaningful accessible names.
- Keyboard operation of playback controls.
- Accessible system tray and native menus where supported.
- Compatibility with display scaling.
- Support for reduced-motion preferences where practical.

Investigate accessibility support available through the current egui and platform integration.

Do not claim full screen-reader compatibility without testing.

Document limitations.

Reserve comprehensive visual accessibility refinement for Phase 9.

## 25. Persistent desktop preferences

Integrate new desktop settings with the existing Phase 5 storage infrastructure.

Persist appropriate preferences for:

- Media control integration.
- System tray behavior.
- Close and minimize behavior.
- Background playback.
- Picture-in-picture geometry.
- Always-on-top behavior.
- Keyboard shortcuts.
- Audio output devices.
- Notifications.
- Power management.
- Startup behavior.
- Discord integration.
- Window placement.

Validate stored settings.

Separate global and profile-specific preferences appropriately.

Use batched or debounced writes.

Do not create a separate redundant configuration database.

## 26. Security and privacy

Preserve all previous security improvements.

Audit:

- Native callback lifetimes.
- Platform FFI safety.
- Local IPC.
- Global shortcut registration.
- Protocol handlers.
- External URL parsing.
- Notification actions.
- Clipboard operations.
- Startup registration.
- System media metadata.
- External service integrations.

Do not expose authentication credentials, signed media URLs, or private data.

Do not introduce unrestricted command execution through deep links, IPC, or command-line arguments.

Ensure private sessions suppress externally published playback activity when required.

Release registered callbacks, hooks, timers, and operating-system handles on shutdown.

Do not weaken operating-system security settings.

## 27. Performance preservation

Ensure platform integrations do not compromise Phase 4 optimizations.

Measure:

- Idle CPU consumption.
- Background CPU consumption.
- RAM usage.
- Thread count.
- Handle count.
- GPU utilization.
- GPU memory usage.
- Startup time.
- Picture-in-picture resource consumption.
- Background audio resource consumption.
- Application shutdown latency.

Avoid permanent polling loops.

Prefer operating-system events and existing application notifications.

Do not initialize optional integrations before they are enabled or required.

Do not create additional active decoders for secondary windows.

Ensure native integrations do not introduce noticeable playback stuttering.

## 28. Cross-platform boundaries

Windows is the primary implementation and verification target.

Keep platform-independent application logic separate from Windows-specific functionality.

Evaluate suitable platform equivalents for future support:

- Windows SMTC.
- Linux MPRIS.
- macOS media-session and remote-command APIs.
- Native tray mechanisms.
- Platform-specific notification systems.
- Platform-specific power-management APIs.

Implement only features that can be verified or reasonably supported in the current environment.

Do not fabricate Linux or macOS compatibility claims.

Provide safe unsupported-platform behavior.

Do not introduce empty implementations merely to claim cross-platform support.

## 29. Functional UI integration

Add only the necessary functional interfaces for desktop features.

Include relevant settings for:

- Background playback.
- System tray.
- Picture-in-picture.
- Keyboard shortcuts.
- Notifications.
- Audio devices.
- Power management.
- Native media controls.

Reuse existing UI components.

Ensure every visible control actually works.

Do not create placeholder settings or nonfunctional toggles.

Do not introduce the final visual redesign, animation system, premium styling, or complete layout changes.

All major UI/UX improvements remain reserved for Phase 9.

## 30. Runtime verification

Perform actual testing of:

- System media keys.
- Windows media controls.
- Media metadata synchronization.
- Rapid video switching.
- Picture-in-picture creation and destruction.
- PiP resizing and movement.
- Fullscreen transitions.
- Background playback.
- Minimize and restore.
- System tray controls.
- Complete application shutdown.
- Keyboard shortcut conflicts.
- Text input focus.
- Multiple application launches.
- URL forwarding.
- Malformed IPC messages.
- Command-line arguments.
- Drag-and-drop.
- Audio device changes.
- System sleep and wake.
- Display changes.
- Multi-monitor operation where available.
- Notifications.
- Private-session isolation.
- Optional integration failures.

Add targeted automated tests where possible.

Use real runtime verification for features that cannot be adequately tested through unit tests.

Do not fabricate test results.

Clearly mark hardware-dependent or platform-dependent scenarios that could not be tested.

## 31. Engineering constraints

- Preserve every existing functional feature.
- Preserve previous architecture and security improvements.
- Preserve playback and networking reliability.
- Preserve Phase 4 performance improvements.
- Reuse Phase 5 persistence and Phase 6 feature infrastructure.
- Retain the existing technology stack.
- Keep modules small and cohesive.
- Minimize new dependencies.
- Avoid additional playback engines.
- Avoid unnecessary GPU copies.
- Avoid speculative abstractions.
- Keep local ytm-rs reference files unmodified.
- Do not implement unrelated features.
- Do not redesign the complete UI.
- Do not prematurely implement the updater or installer pipeline reserved for Phase 8.

## 32. Completion report

Run all required formatting, compilation, linting, testing, integration testing, and release-build checks.

Update relevant project documentation.

Report:

- Implemented native desktop features.
- Existing integrations that were improved.
- Platform-specific architecture.
- Supported keyboard shortcuts.
- Picture-in-picture rendering architecture.
- Background playback behavior.
- Security and privacy considerations.
- Resource consumption before and after implementation.
- Runtime verification results.
- Windows compatibility.
- Untested Linux and macOS functionality.
- Remaining platform limitations.
- Installer-dependent integrations.
- Recommended Phase 8 production readiness and distribution plan.

Do not proceed to Phase 8 automatically.
````

### Work Done & Verified Outcomes

- **Verdict:** `PENDING CI / WINDOWS RUNTIME` *(All Phase 7 code, unit tests, and documentation implemented with zero `Cargo.toml` / `Cargo.lock` edits; automated `cargo fmt`/`check`/`clippy`/`test`/`build` and live Windows desktop validation must run via GitHub Actions `windows-build.yml` and local Windows execution).*
- **Platform Architecture (`src/platform/`):**
  - Replaced monolithic `src/platform.rs` with 9 focused modules (`mod.rs`, `cli.rs`, `deeplink.rs`, `instance.rs`, `power.rs`, `autostart.rs`, `window.rs`, `discord.rs`, `win_shell.rs`, `events.rs`) keeping all Win32/WinRT/COM FFI strictly under `#[cfg(windows)]` with graceful non-Windows degradation.
  - `win_shell.rs` runs a hidden event-driven `GetMessageW` window thread (`0%` idle CPU) hosting Windows 10/11 SMTC (`combase.dll` WinRT ABI + `AssertUnwindSafe` button handler), programmatic 32×32 RGBA tray icon (`Shell_NotifyIconW` + dynamic menu + `NIM_DELETE`), Win32 balloon notifications (`NIF_INFO` + click routing), `ITaskbarList3` progress bar, `WM_POWERBROADCAST`/`WM_WTSSESSION_CHANGE`/`WM_DISPLAYCHANGE`/`WM_APPCOMMAND`, optional `RegisterHotKey` global hotkeys (never global keyboard hooks), and explicit `read_clipboard_text()`.
  - `power.rs` owns a thread-affine `SetThreadExecutionState` keep-awake worker (`Off` / `System` / `Display`), auto-clearing on pause/stop/exit; `window.rs` clamps saved window & PiP geometry onto current monitor work areas (`EnumDisplayMonitors`); `autostart.rs` and `deeplink.rs` manage opt-in per-user `HKCU` startup (`--autostart`) and `yt-rs://` protocol registration without touching browser `https://` defaults; `instance.rs` enforces local single-instance IPC (`\\.\pipe\yt-rs-v1-<16hex>` with `PIPE_REJECT_REMOTE_CLIENTS` on Windows; `0o700` Unix socket elsewhere; `2048`-byte bounded payload); `discord.rs` implements opt-in, disabled-by-default Discord Rich Presence over local IPC.
- **Playback, PiP, Background Audio & Shortcuts (`src/mpv/player.rs`, `src/app/{desktop,shortcuts,state,actions,runner,library}.rs`, `src/storage/global.rs`, `src/ui/`, `src/main.rs`):**
  - Single-decoder `PresentationMode` (`Main`, `MiniPlayer`, `PictureInPicture`, `BackgroundAudio`, `Fullscreen`) routes the single `GlVideoSurface` texture cleanly between Main and a native `eframe` immediate PiP viewport (`show_viewport_immediate`), supporting always-on-top, saved PiP geometry, and PiP playback while the main window is minimized/hidden.
  - Background/audio-only mode calls `MpvPlayer::load_audio_only` / `set_video_enabled(false)` (`vid=no`, audio stream only) to avoid video download and decode when listening in the background.
  - Centralized `ShortcutMap` (`src/app/shortcuts.rs`, 27 actions) handles defaults, conflict detection, text-input focus suppression, custom rebinding in `Library -> Desktop`, and optional global media hotkey specs; added right-click video context menu, hover scroll-wheel volume, back/forward mouse buttons, allowlisted drag-and-drop (`.json`, `.csv`, `.db`, `.ytdb`), and explicit `Paste Link` action.
  - Persisted backward-compatible `DesktopConfig`, `CloseBehavior`, and `PipGeometry` inside `GlobalConfig` (`#[serde(default)]` + sanitized bounds) and added `Library -> Desktop` settings controls & close-behavior prompt.
- **Security & Privacy Guarantees:**
  - Private Session suppresses SMTC title/channel metadata, clears/blocks Discord Rich Presence, and suppresses non-critical notifications.
  - No background clipboard polling (reads only on explicit `Paste Link`), no global keyboard hooks (`RegisterHotKey` only when opted in), strict `yt-rs://` / YouTube URL / IPC payload validation, and no modification of browser `https://` associations.
- **Untested / Deferred Boundaries:**
  - **Pending CI & Windows runtime checks:** `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, `cargo build --release --locked`, and interactive Windows validation (SMTC flyout, tray icon/menu, taskbar progress, multi-viewport PiP WGL rendering, suspend/resume, multi-monitor DPI, single-instance forwarding, HKCU autostart & `yt-rs://`).
  - **Untested non-Windows platforms:** Linux/macOS compile paths degrade OS shell features cleanly by design and remain unbuilt/untested.
  - **Deferred to Phase 8 / Phase 9:** Installer/MSIX/WiX packaging, signed `AppUserModelID` toast identity, auto-updater, and full visual redesign.

---

## Phase 9 - Native UI, motion and release certification

### Original Prompt (As-Is)

# Phase 9 — Premium Native UI/UX, Fluid Animations and Final Release Certification

Act as a senior product designer, native desktop UI engineer, Rust graphics engineer, UX architect, accessibility specialist, and performance engineer.

Continue developing yt-rs from its current state.

The complete parent ytm-rs project is available locally as a read-only reference. All development, modifications, builds, tests, and documentation must remain inside yt-rs.

This is the final development phase.

The objective is to transform yt-rs into an exceptionally polished, professional, genuinely native YouTube desktop application without compromising its functionality, security, modular architecture, playback quality, startup time, memory efficiency, or resource consumption.

The application must not resemble a default egui demo, developer utility, generic AI-generated dashboard, or browser-wrapped website.

## 1. Preparation and existing UI audit

Before modifying anything:

- Read all relevant project documentation.
- Verify the completion and acceptance criteria of Phases 0–8.
- Inspect every existing screen, component, interaction, and application state.
- Launch the actual application and capture baseline screenshots.
- Study the local ytm-rs UI architecture, styling, components, rendering, animations, and interaction patterns.
- Inventory every existing functional control.
- Identify visual inconsistencies, usability problems, accessibility issues, layout problems, and unnecessary visual complexity.
- Establish baseline CPU, GPU, RAM, startup, scrolling, and playback measurements.

Create a complete UI redesign plan before implementation.

Do not blindly copy the reference application's appearance.

Preserve every existing functional feature.

## 2. Product design direction

Create a cohesive visual identity combining:

- YouTube's familiar content organization and navigation.
- The polish of modern Windows native applications.
- The minimalism and playback experience of professional desktop multimedia players.
- The lightweight architectural principles of ytm-rs.

The design should feel:

- Professional.
- Minimal.
- Refined.
- Mature.
- Content-focused.
- Consistent.
- Responsive.
- Native.
- Fluid.

Avoid:

- Excessive gradients.
- Unnecessary glassmorphism.
- Excessive rounded corners.
- Oversized buttons.
- Oversized headings.
- Unnecessary cards and containers.
- Decorative borders around every component.
- Excessive shadows.
- Excessive accent colors.
- Emoji-based interface icons.
- Unnecessary badges.
- Cluttered toolbars.
- Childish illustrations.
- Generic dashboard layouts.
- Debug information exposed in normal screens.
- Animations without functional purpose.

Every visual decision should serve content discovery, navigation, playback, usability, or clear feedback.

## 3. Centralized design system

Create or improve a dedicated design system.

Centralize:

- Semantic colors.
- Surface colors.
- Text colors.
- Accent colors.
- Typography.
- Font weights.
- Spacing.
- Component sizes.
- Icon sizes.
- Corner radii.
- Border widths.
- Shadows.
- Animation durations.
- Animation easing.
- Interaction states.
- Focus indicators.
- Responsive layout thresholds.

Do not scatter arbitrary colors, spacing values, font sizes, and animation constants throughout individual UI modules.

Use consistent design tokens.

Keep the design system lightweight and idiomatic to egui.

Do not introduce a heavyweight external UI framework.

## 4. Theme system

Implement complete, consistent themes:

- Light.
- Dark.
- Follow system.
- Optional AMOLED black.

Support an appropriate configurable accent color if it can be implemented consistently.

Ensure every application surface follows the selected theme, including:

- Navigation.
- Video cards.
- Search.
- Player controls.
- Settings.
- Menus.
- Dialogs.
- Tooltips.
- Notifications.
- Context menus.
- Picture-in-picture.
- Mini-player.
- Scrollbars.
- Loading placeholders.
- Error states.

Do not leave hardcoded dark surfaces in light mode or vice versa.

Ensure appropriate text contrast and clear visual hierarchy.

Support smooth theme transitions where practical without producing unnecessary rendering overhead.

Respect system theme changes when Follow System is enabled.

Persist theme preferences through the existing storage infrastructure.

## 5. Typography

Establish a consistent typography system.

Prefer an appropriate native system font or a carefully selected licensed bundled font.

Use appropriate typography for:

- Page headings.
- Section headings.
- Video titles.
- Channel names.
- Secondary metadata.
- Search input.
- Settings labels.
- Descriptions.
- Comments.
- Captions.
- Tooltips.
- Player controls.
- Technical diagnostics.

Avoid unnecessary font families and weights.

Use appropriate line height and text wrapping.

Handle:

- Long video titles.
- Long channel names.
- Multilingual text.
- Unicode.
- Emoji appearing in actual YouTube content.
- Font fallback.
- High-DPI displays.

Do not render text at uncomfortable sizes merely to fit more content.

Ensure text remains sharp and readable.

## 6. Iconography

Implement a consistent professional vector icon system.

Use an appropriately licensed icon collection or carefully implemented native vector icons.

Ensure consistent:

- Stroke width.
- Visual weight.
- Icon dimensions.
- Alignment.
- Corner treatment.
- Active and inactive states.
- Hover behavior.

Include appropriate icons for navigation, playback, settings, search, account operations, playlists, subscriptions, history, filtering, notifications, and desktop integrations.

Do not use Unicode symbols or emojis as substitutes for ordinary interface icons when professional vector icons are available.

Avoid unnecessary icon-rendering dependencies.

Provide tooltips and accessible names for icon-only controls.

## 7. Main window and native window chrome

Redesign the main application shell.

Provide a refined title bar with:

- Application identity.
- Appropriate navigation controls.
- Window controls.
- Search integration where appropriate.
- Relevant account and application actions.

Evaluate custom window chrome only if it can preserve native window behavior.

Preserve:

- Window dragging.
- Native resizing.
- Double-click maximize.
- Minimize.
- Maximize.
- Restore.
- Close.
- System menus.
- Snap layouts where supported.
- DPI scaling.
- Multi-monitor support.
- Keyboard accessibility.

Investigate supported Windows 11 visual capabilities, including native corner preferences and appropriate backdrop effects.

Do not fake native effects using expensive continuous rendering.

Keep the application visually correct on platforms where those effects are unavailable.

Do not compromise operating-system window functionality for visual appearance.

## 8. Sidebar and navigation

Create a refined collapsible navigation sidebar.

Organize existing destinations logically.

Potential primary destinations include:

- Home.
- Subscriptions.
- Shorts.
- History.
- Watch Later.
- Favorites.
- Playlists.
- Settings.

Display other existing destinations where appropriate.

Support:

- Expanded sidebar.
- Compact icon-only sidebar.
- Clear active-page indication.
- Hover and focus states.
- Smooth expansion and collapse.
- Contextual tooltips.
- Responsive behavior.
- Persistent user preference.

Avoid making the sidebar unnecessarily wide.

Keep navigation available without consuming excessive viewing space.

Preserve navigation history and previous scroll positions.

Do not introduce duplicate navigation systems.

## 9. Search experience

Redesign the search interface.

Provide:

- Clear search input.
- Appropriate search icon.
- Clear-text action.
- Search suggestions.
- Recent search history.
- Keyboard navigation through suggestions.
- Search submission.
- Supported content filters.
- Search result counts only when actually available.

Create a polished suggestion dropdown.

Use appropriate transition animations.

Cancel outdated suggestions.

Do not allow dropdown animations to interfere with typing responsiveness.

Preserve search state while navigating.

Make opening pasted YouTube links intuitive.

Ensure search filters are easy to discover without cluttering the interface.

## 10. Home page and video feeds

Create a professional, responsive content feed.

Implement:

- Responsive video grids.
- Appropriate thumbnail aspect ratios.
- Consistent thumbnail corner treatment.
- Readable video titles.
- Channel names.
- Channel avatars where appropriate.
- Duration indicators.
- Live indicators.
- Watched-progress indicators.
- Relevant metadata.
- Context actions.
- Topic filters where supported.

Adjust the number of grid columns according to available content width.

Avoid excessively large gaps.

Avoid wrapping every video into a heavily bordered dashboard card.

Use thumbnails as the main visual focus.

Provide subtle hover and press feedback.

Preserve virtualization and efficient image loading.

Do not load unnecessary thumbnails outside visible or near-visible regions.

Avoid automatic thumbnail video previews by default unless they can be implemented efficiently and optionally.

## 11. Loading experiences

Replace generic loading states with meaningful, lightweight loading interfaces.

Use:

- Skeleton placeholders for video grids.
- Appropriate loading indicators for metadata.
- Inline loading states for pagination.
- Thumbnail placeholders.
- Progressive rendering of available content.
- Clear retry actions.

Avoid blocking an entire page while unrelated information loads.

Do not use fabricated video metadata as placeholders.

Skeleton animations should be lightweight and stop when no longer visible.

Respect reduced-motion preferences.

Do not repeatedly animate loading placeholders during ordinary cached navigation.

## 12. Complete watch-page redesign

The watch page is the most important screen.

Create a clean, professional, content-focused layout.

Prioritize:

1. The video itself.
2. Essential playback controls.
3. Video title and channel information.
4. Relevant video actions.
5. Description and chapters.
6. Recommendations.
7. Comments.

Use available width efficiently.

Support adaptive layouts for:

- Small windows.
- Normal desktop windows.
- Maximized windows.
- Ultrawide displays.
- Fullscreen.
- Theater mode.
- Embedded mini-player.

Avoid unnecessary framing around the video surface.

Ensure metadata and recommendations never obscure essential playback controls.

Preserve playback while navigating compatible watch-page sections.

## 13. Premium video player controls

Completely refine the existing player control presentation without rewriting the underlying playback engine.

Provide polished controls for existing features, including:

- Play and pause.
- Previous and next.
- Volume.
- Mute.
- Current time.
- Duration.
- Playback speed.
- Audio language.
- Captions.
- Quality selection.
- Settings.
- Fullscreen.
- Theater mode.
- Mini-player.
- Picture-in-picture.
- Chapters.
- Looping.
- Screenshots where supported.

Create an elegant overlay control bar.

Controls should:

- Appear appropriately during interaction.
- Hide when inactive during normal playback.
- Remain available when paused.
- Remain visible when keyboard-focused.
- Remain visible while interacting with menus.
- Never disappear while the user is actively manipulating a control.

Use subtle opacity and position transitions.

Keep overlays readable over bright and dark video content.

Do not permanently obscure unnecessary portions of the video.

Avoid expensive blur effects over continuously changing video frames.

## 14. Playback timeline

Create a high-quality interactive timeline.

Display appropriate:

- Played progress.
- Remaining duration.
- Buffered information when reliable.
- Chapter markers.
- SponsorBlock segments.
- Seek position.
- Timestamp preview.
- Current chapter.

Support:

- Click-to-seek.
- Drag-to-seek.
- Keyboard seeking.
- Hover timestamp preview.
- Smooth scrubber behavior.
- Accurate time updates.
- Chapter navigation.

Evaluate thumbnail seek previews using available backend-provided storyboard data where supported.

Do not generate preview frames by repeatedly decoding or seeking the active video.

Keep preview retrieval bounded and cached.

Do not visually represent unbuffered regions as buffered.

Preserve existing seek performance and cancellation behavior.

## 15. Player settings menus

Implement professional, compact player settings menus.

Organize controls logically.

Potential categories:

- Playback speed.
- Video quality.
- Audio track.
- Subtitles.
- Repeat.
- Playback behavior.
- Advanced video settings.

Support nested menus where appropriate.

Use smooth transitions between menu levels.

Provide clear selected states.

Display accurate available quality information, including resolution, FPS, HDR, and codec where appropriate.

Do not expose unsupported options.

Keep advanced technical controls separate from common settings.

Avoid covering excessive portions of the video.

## 16. Fullscreen and theater mode

Refine fullscreen and theater-mode experiences.

Ensure:

- Smooth transitions.
- Correct aspect ratio.
- Appropriate control positioning.
- Cursor hiding when suitable.
- Keyboard accessibility.
- Correct Escape behavior.
- Reliable multi-monitor behavior.
- Appropriate subtitle placement.
- Accurate timeline behavior.

Avoid restarting playback during presentation-mode changes.

Preserve the existing video decoder and stream wherever possible.

Do not recreate the rendering context unnecessarily.

Maintain smooth video playback during transitions.

## 17. Mini-player and picture-in-picture design

Redesign the embedded mini-player and native PiP controls.

Provide:

- Clean compact layout.
- Minimal playback controls.
- Appropriate hover behavior.
- Clear close action.
- Return-to-player action.
- Resize and move affordances where appropriate.
- Current video information where space permits.

Implement a visually coordinated transition between the main watch page and the embedded mini-player.

Investigate morph-style transitions where technically compatible.

Preserve one playback engine and one authoritative playback state.

Do not introduce duplicate decoding or networking for visual transitions.

Native external-window transitions must respect platform and graphics-context constraints.

If a true shared-element transition is not technically viable, implement the closest reliable lightweight alternative and document the limitation.

## 18. Channel pages

Redesign channel pages.

Provide a cohesive layout for:

- Banner.
- Avatar.
- Channel name.
- Handle.
- Description.
- Subscription actions.
- Subscriber information where available.
- Content tabs.
- Videos.
- Shorts.
- Live streams.
- Playlists.
- Community posts.

Use clear tab navigation and selected-state indicators.

Preserve scroll position when switching tabs where appropriate.

Avoid oversized channel headers that consume excessive screen space.

Make channel browsing feel consistent with the home feed and search experience.

## 19. Comments and discussion

Redesign comments and replies.

Provide:

- Avatar.
- Author.
- Timestamp.
- Comment text.
- Like information.
- Creator indicators where available.
- Reply controls.
- Expand and collapse actions.
- Sorting controls.
- Pagination.
- Comment input where supported.

Use appropriate indentation and spacing for replies.

Avoid excessive nested card borders.

Handle long comments and links gracefully.

Support clickable timestamps.

Preserve efficient rendering of large comment lists.

Do not load or render all nested replies unnecessarily.

## 20. Playlists and playback queue

Create a professional playlist and queue experience.

Support appropriate existing actions for:

- Playlist browsing.
- Creating and editing playlists.
- Reordering.
- Removing entries.
- Playing selected videos.
- Shuffle.
- Repeat.
- Queue management.
- Context actions.
- Search within collections.

Provide clear current-playing indicators.

Use efficient drag-and-drop reordering.

Animate list reordering smoothly when practical.

Avoid rebuilding entire lists during every drag operation.

Keep queue controls accessible while watching a video.

Preserve playback state while modifying the queue.

## 21. History, subscriptions and local library

Redesign all local-library screens.

Ensure consistent treatment of:

- Watch history.
- Subscriptions.
- Favorites.
- Watch Later.
- Local playlists.
- Remote playlists.
- Search history.
- Continue watching.

Provide clear organization, sorting, filtering, and search controls.

Use meaningful empty states.

Visually distinguish local data from Google-account data where necessary.

Keep destructive actions discoverable but protected against accidental use.

Do not clutter ordinary browsing with unnecessary confirmation dialogs.

## 22. Shorts experience

Refine the existing Shorts experience for desktop use.

Provide:

- Correct vertical video presentation.
- Appropriate surrounding space.
- Convenient next and previous navigation.
- Minimal playback controls.
- Video metadata.
- Channel information.
- Comments.
- Existing collection and sharing actions.

Avoid blindly reproducing a narrow mobile interface across the entire desktop window.

Use smooth, efficient transitions between Shorts.

Do not maintain multiple active video decoders to achieve animations.

Preserve the user's option to hide Shorts.

## 23. Settings redesign

Create a complete, professionally organized settings experience.

Group existing settings into logical categories, such as:

- General.
- Appearance.
- Playback.
- Video.
- Audio.
- Streaming and buffering.
- Performance.
- Subtitles.
- Privacy.
- History and library.
- Storage and cache.
- Accounts and profiles.
- Desktop integration.
- Keyboard shortcuts.
- External integrations.
- Updates.
- Advanced.
- About.

Use an appropriate settings navigation structure.

Support settings search where practical.

Provide clear descriptions for technical options.

Distinguish recommended defaults from advanced settings.

Use appropriate controls:

- Toggles.
- Sliders.
- Dropdowns.
- Radio selections.
- Input fields.
- Keybinding editors.
- Action buttons.

Avoid presenting every setting as an oversized card.

Every setting must reflect actual application state and functionality.

Do not introduce fake settings.

Provide reset-to-default behavior where appropriate.

## 24. Account and profile experience

Refine the account and local-profile interfaces.

Provide clear access to:

- Current local profile.
- Google-account state.
- Profile switching.
- Account sign-in.
- Sign-out.
- Local library isolation.
- Relevant privacy settings.

Clearly distinguish local profiles from authenticated accounts.

Do not expose cookies, tokens, or other sensitive authentication information.

Maintain all previously implemented authentication safety improvements.

Do not redesign authentication in a way that weakens browser or credential security.

## 25. Menus, popovers and dialogs

Create a unified component system for:

- Context menus.
- Dropdowns.
- Tooltips.
- Popovers.
- Confirmation dialogs.
- Selection dialogs.
- Error dialogs.
- Settings overlays.
- Notifications.
- Toast messages.

Ensure consistent positioning, spacing, typography, animation, focus management, and dismissal behavior.

Support:

- Escape dismissal.
- Outside-click dismissal where appropriate.
- Keyboard navigation.
- Correct layering.
- Focus restoration.
- Safe handling near window boundaries.

Use destructive confirmations only when warranted.

Avoid stacking unnecessary modal dialogs.

Do not block the UI thread while waiting for asynchronous operations.

## 26. Empty states and error experiences

Design meaningful states for:

- No search results.
- Empty history.
- Empty playlists.
- No subscriptions.
- No internet connection.
- Failed playback.
- Unavailable video.
- Authentication failure.
- Unsupported content.
- Failed metadata requests.
- Failed updates.
- Missing optional dependencies.

Explain what happened in concise, understandable language.

Provide relevant recovery actions.

Avoid exposing raw technical error messages in ordinary interfaces.

Keep detailed diagnostics accessible separately.

Do not fabricate success messages or hide real errors.

Preserve available cached content during partial failures.

## 27. Centralized animation architecture

Build or improve a lightweight, reusable animation system suitable for immediate-mode egui rendering.

Support appropriate:

- Opacity transitions.
- Position transitions.
- Size transitions.
- Color transitions.
- Scale transitions.
- Expand and collapse.
- Shared-element transitions.
- Spring-based motion where appropriate.
- Easing-based motion.
- Animated state changes.

Use stable component identities.

Use elapsed-time-based animation rather than frame-count-based animation.

Animations must work consistently across different refresh rates.

Support interruption and reversal without abrupt jumps.

Avoid allocating unnecessary animation objects every frame.

Remove inactive animation state when no longer needed.

Use egui repaint scheduling appropriately.

Request animation frames only while an animation is active.

Do not implement a permanent global animation render loop.

## 28. Motion design and micro-interactions

Introduce purposeful animations throughout the application where they improve interaction quality.

Examples:

- Button hover and press.
- Toggle transitions.
- Sidebar expansion.
- Navigation selection.
- Search suggestions.
- Dropdown opening.
- Dialog appearance.
- Thumbnail loading.
- Playlist reordering.
- Progress indicators.
- Player control appearance.
- Mini-player transitions.
- Settings category changes.
- Theme changes.
- Toast notifications.

Use restrained, consistent motion.

Prefer short feedback animations for frequently used actions.

Avoid delaying actions until an animation finishes.

Do not replay entrance animations unnecessarily whenever an immediate-mode widget is reconstructed.

Do not animate every element simply because animation support exists.

Motion should communicate hierarchy, continuity, interaction feedback, or state changes.

## 29. Morph and shared-element transitions

Investigate visually continuous transitions between related interface elements.

Potential transitions include:

- Video thumbnail to watch-page player.
- Main player to mini-player.
- Mini-player back to main player.
- Search field between compatible layouts.
- Navigation indicator movement.
- Expanded and compact sidebar.
- Playlist and queue panels.
- Settings panels.

Use lightweight geometry interpolation and appropriate clipping.

Prefer reusing existing textures and rendered content.

Do not create additional video decoders.

Do not introduce unnecessary GPU readbacks.

Do not capture full-window screenshots continuously to simulate transitions.

Implement transitions only where they remain technically reliable and visually beneficial.

Keep interaction responsive during transition interruptions.

## 30. Scrolling and interaction responsiveness

Refine scrolling behavior.

Support smooth wheel scrolling and trackpad input where available.

Ensure:

- Responsive scrolling.
- Accurate scroll restoration.
- Appropriate scroll boundaries.
- Smooth content insertion.
- Stable layouts during image loading.
- Efficient list virtualization.
- Appropriate keyboard scrolling.

Avoid excessive artificial inertia.

Do not make scrolling feel disconnected from input.

Preserve performance in large feeds, long playlists, and comment sections.

Do not disable virtualization for animation purposes.

## 31. Responsive layout and display scaling

Audit the entire application across different window dimensions.

Support:

- Small desktop windows.
- Standard laptop displays.
- Full HD displays.
- High-resolution displays.
- Ultrawide displays.
- High-DPI displays.
- Mixed-DPI multi-monitor configurations.

Use logical dimensions appropriately.

Adapt:

- Grid columns.
- Navigation width.
- Player dimensions.
- Recommendations.
- Settings layouts.
- Toolbars.
- Dialog sizes.
- Search width.
- Text wrapping.
- Control placement.

Do not rely on one fixed development-machine resolution.

Prevent overlapping, clipped, unreachable, or offscreen controls.

## 32. Accessibility

Perform a comprehensive accessibility audit.

Improve:

- Keyboard-only navigation.
- Logical focus order.
- Visible focus indicators.
- Accessible control names.
- Appropriate contrast.
- Font scaling.
- Reduced-motion preferences.
- Tooltip accessibility.
- Dialog focus management.
- Screen-reader support where the existing stack permits.
- Non-color-only status indicators.

Ensure controls remain usable without requiring hover.

Provide a reduced-motion mode that disables or simplifies nonessential animations.

Do not claim screen-reader compatibility or accessibility conformance unless properly verified.

Document platform and framework limitations.

## 33. Animation and graphics performance

Preserve the established Phase 4 performance improvements.

Measure:

- UI frame times.
- Animation frame times.
- CPU utilization.
- GPU utilization.
- RAM consumption.
- GPU memory consumption.
- Idle CPU usage.
- Paused playback resource consumption.
- Scrolling performance.
- Animation interruption behavior.
- Video dropped frames.

Avoid:

- Continuous repainting while idle.
- Per-frame texture allocation.
- Unnecessary layout recalculation.
- Expensive full-screen blur effects.
- Redundant GPU synchronization.
- Unbounded animation caches.
- Excessive overdraw.
- Unnecessary video-frame copying.
- Duplicate decoding.

Animation overhead must not interfere with video playback.

Use appropriate rendering priorities.

Target the display refresh rate during interaction where practical.

Allow the application to return to idle immediately after animations finish.

## 34. Modular UI architecture

Maintain the small, dedicated module structure established during Phase 0.

Organize existing UI code into cohesive responsibilities for:

- Design tokens.
- Themes.
- Typography.
- Icons.
- Animations.
- Shared widgets.
- Application shell.
- Navigation.
- Pages.
- Video cards.
- Player controls.
- Timeline.
- Mini-player.
- PiP.
- Settings.
- Menus.
- Dialogs.
- Notifications.
- Accessibility.

Do not accumulate the redesign inside one giant ui.rs or ui/mod.rs file.

Keep UI components independent of direct network requests.

Keep playback coordination in the existing application and playback layers.

Use reusable components without introducing unnecessary abstractions.

Avoid duplicating component behavior across screens.

## 35. Functional preservation

Create and maintain a before-and-after feature matrix.

Verify that every existing functional feature remains present and accessible.

Pay particular attention to advanced or less frequently used features that might accidentally disappear during the redesign.

Do not remove features merely to achieve a cleaner layout.

Instead, use progressive disclosure, appropriate menus, advanced settings, and logical organization.

Do not replace real functionality with mockups, placeholder buttons, simulated data, or nonfunctional visual controls.

Every visible interactive control must work as advertised.

## 36. Visual verification

Launch the actual application throughout development.

Capture screenshots of:

- Home.
- Search.
- Search suggestions.
- Channel pages.
- Watch page.
- Player settings.
- Fullscreen.
- Theater mode.
- Mini-player.
- Picture-in-picture.
- Comments.
- Playlists.
- Queue.
- History.
- Subscriptions.
- Shorts.
- Settings.
- Account and profile selection.
- Dialogs.
- Error states.
- Empty states.
- Loading states.
- Light theme.
- Dark theme.
- Compact navigation.

Inspect the actual rendered screenshots for:

- Alignment.
- Spacing.
- Typography.
- Contrast.
- Clipping.
- Inconsistent icon sizes.
- Excessive visual clutter.
- Incorrect theme colors.
- Layout overflow.
- Broken controls.
- Inappropriate component dimensions.

Test multiple window sizes and DPI settings.

Do not declare the redesign visually complete based on source-code inspection alone.

## 37. Iterative design refinement

Perform at least one complete visual review after the initial redesign.

Identify remaining inconsistencies and usability issues.

Refine individual components instead of repeatedly redesigning the entire application.

Prioritize visual consistency across the whole application.

Ensure frequently used interactions require minimal effort.

Evaluate the interface from the perspective of a normal YouTube user, not only a developer familiar with the codebase.

Do not mistake adding more decoration for improving design quality.

## 38. Final application branding

Finalize a consistent application identity.

Include:

- Application icon.
- Executable icon.
- Window icon.
- System tray icon.
- Installer icon.
- About screen.
- Appropriate application metadata.

Keep branding minimal and professional.

Use consistent icon variants across different display sizes.

Avoid copying official YouTube trademarks or implying official affiliation.

Review applicable asset licensing.

Update Phase 8 packaging resources with the finalized identity.

## 39. Final regression testing

Repeat all applicable feature and runtime tests established during previous phases.

Verify:

- Search.
- Navigation.
- Feeds.
- Video playback.
- Audio playback.
- Hardware acceleration.
- Quality switching.
- Adaptive streaming.
- Seeking.
- Captions.
- Audio languages.
- Comments.
- Playlists.
- Queue.
- Autoplay.
- Subscriptions.
- History.
- Profiles.
- Authentication.
- External integrations.
- Background playback.
- Picture-in-picture.
- System media controls.
- System tray.
- Shortcuts.
- Settings.
- Import and export.
- Backup and restoration.
- Updates.

Verify that animations do not alter functional state incorrectly.

Test rapid clicking, repeated navigation, animation interruption, window resizing, and simultaneous playback interactions.

Never fabricate verification results.

## 40. Final performance certification

Compare the final application against the Phase 4 and Phase 8 baselines.

Measure:

- Cold startup.
- Warm startup.
- Time to interactive UI.
- Time to first video frame.
- Idle RAM.
- Idle CPU.
- Playback CPU.
- GPU decoding utilization.
- GPU rendering utilization.
- GPU memory.
- UI frame-time distributions.
- Scrolling performance.
- Dropped video frames.
- Animation responsiveness.
- Background playback overhead.
- Picture-in-picture overhead.
- Battery consumption where measurable.
- Executable size.
- Installed size.

Use equivalent workloads.

Do not reduce video quality or remove functionality to improve benchmark results.

Investigate material regressions.

Retain visual effects only when their cost is acceptable.

The application should remain lightweight after the redesign, not merely before it.

## 41. Final production readiness checks

Repeat applicable Phase 8 acceptance checks.

Re-run:

- Formatting checks.
- Compilation.
- Clippy.
- Unit tests.
- Integration tests.
- Dependency audits.
- License audits.
- Security checks.
- Release builds.
- Packaging validation.
- Runtime smoke tests.

Rebuild the portable package and installer using the final application.

Verify installation, upgrades, uninstallation, data preservation, and update behavior.

Test the final packaged build outside the development repository.

Do not publish automatically.

Do not declare a stable public release while critical security, functionality, licensing, compatibility, or distribution blockers remain unresolved.

## 42. Final documentation

Update all relevant project documentation.

Include:

- Final architecture.
- Final feature matrix.
- Design system.
- Theme architecture.
- Animation architecture.
- Accessibility capabilities.
- Supported platforms.
- Performance benchmarks.
- Build instructions.
- Installation instructions.
- Troubleshooting.
- Security considerations.
- Licensing.
- Known limitations.
- Release notes.

Keep documentation concise and synchronized with the actual implementation.

Remove obsolete development assumptions and outdated instructions.

Preserve useful historical development records.

## 43. Engineering constraints

- Preserve every existing functional feature.
- Retain Rust, egui, eframe, Glow, libmpv, Tokio, and reqwest unless a separately approved decision justifies a change.
- Do not migrate to Electron, Tauri, HTML/CSS-based application rendering, or another GUI framework merely to simplify styling.
- Preserve native GPU video rendering.
- Preserve hardware acceleration.
- Preserve all previous security improvements.
- Preserve modular architecture.
- Preserve resource efficiency.
- Preserve local storage and privacy guarantees.
- Keep UI modules small and cohesive.
- Avoid unnecessary dependencies.
- Avoid heavyweight animation frameworks.
- Keep the local ytm-rs reference completely unmodified.
- Do not introduce unrelated features.
- Do not use placeholder functionality.
- Do not remove advanced functionality for visual simplicity.
- Do not sacrifice native behavior for custom appearance.
- Never fabricate screenshots, performance results, tests, or compatibility claims.

## 44. Final deliverables

Produce:

1. Complete final yt-rs source code.
2. Optimized release executable.
3. Portable Windows distribution.
4. Windows installer where supported.
5. Final application icons and assets.
6. Updated project documentation.
7. Final feature verification matrix.
8. Before-and-after UI screenshots.
9. Final performance benchmark report.
10. Security and dependency audit report.
11. Licensing and attribution information.
12. Release checksums and applicable SBOM.
13. Known limitations and remaining blockers.
14. Final release-readiness assessment.

Provide exact artifact paths and measured package sizes.

Distinguish completed, verified, partially implemented, unsupported, and blocked functionality.

## 45. Completion criteria

The project is complete only when:

- The application has a cohesive, premium, native visual identity.
- Every existing functional feature remains accessible.
- All visible controls work correctly.
- Navigation is intuitive.
- Animations are smooth, consistent, interruptible, and efficient.
- All supported themes are visually consistent.
- Layouts adapt correctly to supported window dimensions.
- Video playback remains smooth.
- Hardware acceleration remains functional.
- Idle resource usage remains low.
- No material unexplained performance regressions exist.
- Required security and licensing checks pass.
- Automated tests and applicable runtime verification are complete.
- Final distribution artifacts are generated and tested.
- Remaining limitations are clearly documented.

Do not mark the project complete simply because the application compiles or looks visually attractive.

The final result must be a polished, reliable, lightweight native YouTube desktop application suitable for real everyday use.

### Work Done & Verified Outcomes

See the [design plan and feature matrix](docs/PHASE9.md), [benchmarks](BENCHMARKS.md) and [verification log](PROGRESS.md). Release certification remains open.
