# Reference Analysis: `../` (`ytm-rs` v0.4.2)

Comparative architectural findings from inspecting `ytm-rs` v0.4.2 (mirrored read-only inside [reference/](reference/) alongside parent `../` locally).

## 1. Licensing & Attribution Boundary
- [reference/LICENSE](reference/LICENSE) and [reference/Cargo.toml](reference/Cargo.toml) specify **`GPL-3.0-only`**. Portions integrate third-party code (`SongRec` 0.8.2 GPL-3.0 in `recognize/`, `Kawarp` MIT adapted into `shader.rs`/`art.rs`, `Better Lyrics` in `ui/karaoke.rs`, `AirplayKit` MIT notes in `airplay/ap2.rs`) and local `[patch.crates-io]` forks in `vendor/` (`epaint`, `souvlaki`, `winit`).
- Studying architectural techniques imposes no copyleft obligation, provided `yt-rs` never copies or translates `ytm-rs` source code.

## 2. Architecture Comparison

| Area | `ytm-rs` (`../`) Pattern | Current `yt-rs` State | Takeaway for `yt-rs` |
| --- | --- | --- | --- |
| Stale-response prevention | Monotonic never-reset `epoch`, `generation`, `Loads`, and per-feature `round` IDs; `Backend::send` panic isolation + `Resp::ended()` cleanup | Route/ID string match only (`drain_messages`); no `epoch` or request ticket | Adopt monotonic `epoch` + request `generation` IDs + backend panic safety in Phase 1 |
| Streaming & recovery | `stream.rs` 4-worker range scheduler, `FIRST=64KB`+`256KB` blocks, per-chunk 20s stall timer, mid-stream `403` URL refresh (`MAX_REFRESHES=2`), CDN `mn` `second_host` failover | Single `ChunkReader` + 1 lookahead (`2 MiB`/`256 KiB`) via `mpv` `ytchunk://`; retries once (`100ms`), no 403 refresh or `second_host` | Retain `libmpv` + `ytchunk://` demuxer (zero-copy GPU decode); add 403 URL refresh + `second_host` failover to `streams::chunked` in Phase 2 |
| Client ladder & decipher | `WebMusic` (Premium + `rquickjs` EJS + `.qbc` bytecode cache) + `VisionOsHls` sticky fallback + `IosProducer` + `yt-dlp` SHA-256 download (`0o600` temp dir + group kill) | `VisionOs -> IosProducer -> Ios -> Android` (`10s` each) -> `yt-dlp` from `PATH` | Stagger/timeout client probes faster; keep `0o600` temp cookie dir + cleanup guard; evaluate `rquickjs` only when needed |
| Image & GPU cache | Startup-trimmed `64 MiB` disk LRU, `32 MiB` RAM cap, `64 MiB` GPU LRU with `forget()` of duplicate CPU decode copies, `60s` hidden working-set trim | `ThumbCache`: 120 FIFO `TextureHandle`s in RAM only, decodes in async Tokio worker, no disk cache or cancel | Add true LRU + RAM/GPU caps + `spawn_blocking` decode + hidden-window trim in Phase 3 |
| Frame pacing | `raw_input_hook` (`frame_pace` 60Hz hover throttle) + `pace::frame` (`0.9 / refresh_hz`) + adaptive `0 / 1 / 4 / 30 / 60 fps` | Unpaced `request_repaint_after(100ms)` + `on_mpv_render_update` (~115–343 Hz under `YT_NO_VSYNC`) | Adopt monitor-aware UI frame pacing (`0` idle, matched video Hz) in Phase 3 |
| Auth & WebView | Subprocess `--login` + `--disable-features=DeviceBoundSessions,...`, profile wipe (`forget`), `2560B` chunked keyring + `0o600` fallback, `RotateCookies` + 2-stage revocation check | Subprocess `--login` + same WebView2 flags + profile wipe + `2560B` keyring chunks + `Set-Cookie` rotation | Add non-blocking keyring writes and explicit `RotateCookies` / 2-step revocation guard in Phase 1 |
| Platform integration | Detached platform workers (`souvlaki`, `awake`, `notify`, `tray`, Win32 subclassing `+1px` GL fullscreen workaround, Linux `M_ARENA_MAX=2` / `malloc_trim`) | Cross-platform `platform.rs` handles data dir, WebView flags, keyring chunk, `libmpv` discovery only | Keep desktop integrations modular (`platform` submodules) when added in Phase 4 |

## 3. Structural Weaknesses to Avoid from `../`
- **Monolithic files & god structs:** `ui::App` (~630 fields), `pages.rs` (`5,797` lines), `backend.rs` (`4,660` lines), and `ytm.rs` (`333 KB`) make navigation and parallel edits slow. `yt-rs` enforces smaller feature-scoped modules (`ARCHITECTURE.md`).
- **Uncancelled background work:** Fire-and-forget API tasks & thumbnail downloads run to completion when users navigate rapidly; sync `Lanczos3` cover resize runs on UI thread; blocking `std::fs` writes occur in async notification workers; `daemon` threads are detached on exit.

## 4. Audio-First vs. 4K60 Video-First Architectural Differences
- `ytm-rs` treats audio (`rodio` + `symphonia`) as continuous master state and runs video (`src/video.rs`) as an optional, CPU-only `openh264` overlay (`<=1080p`, explicitly avoiding `60fps`, buffering 12 decoded RGBA `ColorImage`s, destroyed immediately when hidden).
- `yt-rs` is video-first: **CPU software decoding cannot sustain 4K60 AV1/VP9/HDR**. Keeping `libmpv` offscreen FBO rendering with `hwdec=auto-safe` (`d3d11va-copy` -> VCN GPU decode) + `hable` tone-mapping keeps 4K60 GPU frame time `< 2 ms`, with higher baseline RSS (`~440–670 MiB` vs audio-only) driven by `96 MiB` demuxer cache and decoded 4K surfaces.

## 5. Phase 5 storage reference

The reference app's cache management operates on an explicit list of disposable directories and leaves credentials and library data outside that list. Its settings format marks the application and format version and exports selected portable preferences. Playlist transfer preserves source order. The standalone implementation follows those architectural boundaries with its own SQLite library and cache databases, and handles recognized reference-format inputs through [its import parser](src/storage/portability.rs).

## 6. Phase 6 discovery reference

The parent separates search result groups, browse targets, and continuation requests. Its playlist mutations distinguish stable video IDs from an item's position within a playlist, which matters for duplicate entries. The standalone client uses typed public links and a bounded continuation reader. It preserves sequence in a remote queue and applies the existing local uniqueness rules when importing into SQLite. It keeps account mutation behavior out of the public browse routes. See the [Phase 6 feature audit](PHASE6.md).
