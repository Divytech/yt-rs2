# yt-rs Security & Safety Architecture

## 1. Threat Model & Trust Boundaries
`yt-rs` processes untrusted remote data (YouTube InnerTube JSON, thumbnail images, caption XML/JSON, optional SponsorBlock/RYD/DeArrow responses, external `yt-rs://` deep links, drag-and-drop files, and signed update manifests) inside a native desktop process.

Primary trust boundaries:
1. **Network & TLS boundary:** All production API, stream, enrichment, and update traffic requires HTTPS with OS-verified TLS certificates. Plaintext `http://` is permitted only inside `#[cfg(test)]` loopback tests.
2. **OS & DLL loading boundary:** Windows system DLLs (`combase.dll`, `wtsapi32.dll`, `bcrypt.dll`) are loaded exclusively from `%SystemRoot%\System32` via `GetSystemDirectoryW` to prevent DLL search-order hijacking in portable/download directories.
3. **Credential boundary:** Optional Google session cookies (`SAPISID`, `__Secure-1PAPISID`, `__Secure-3PAPISID`, etc.) are stored exclusively in the OS keyring (`keyring` crate -> Windows Credential Manager), chunked for Windows' 2,560-byte secret limit, and zeroized in memory with volatile writes on drop (`src/auth/vault.rs`). Credentials are never written to SQLite, `global.json`, logs, crash reports, diagnostic exports, or portable data folders.
4. **Local IPC & CLI boundary:** Single-instance named pipe IPC (`Local\yt-rs-ipc-*`) enforces bounded message sizes, strict JSON deserialization, and deep-link/URL validation identical to CLI parsing.
5. **External URL & drag-and-drop boundary:** Only strict `https://` URLs with validated hosts can be opened in the OS browser; drag-and-drop rejects executable extensions and oversized inputs.

## 2. Phase 8 Security Hardening Summary
The following concrete hardening changes were implemented and audited in Phase 8:
1. **Eliminated Windows system DLL search-order hijacking:** Added `platform::load_system32_library()` (`src/platform/mod.rs`) using `GetSystemDirectoryW` and migrated `combase.dll` and `wtsapi32.dll` (`src/platform/win_shell.rs`) plus `bcrypt.dll` (`src/platform/updater.rs`) to absolute System32 paths.
2. **Blocked HTTPS-to-HTTP redirect downgrades:** Replaced default reqwest redirects in `src/api/innertube.rs` with a custom policy capping hops at 5 and rejecting any downgrade to non-`https` outside `cfg!(test)`.
3. **Closed release-build HTTP stream bypass:** Gated `http://` acceptance in `StreamRegistry::register` (`src/streams/chunked.rs`) strictly behind `cfg!(test)` so release builds accept only `https://`.
4. **Secret-free rotating logs, crash reports & diagnostic exports:** Added `error::sanitize_log_text` (`src/error.rs`) stripping inline `http(s)://` signed stream URLs and auth cookie/header values (`SAPISID=`, `Authorization:`, `Cookie:`, etc.), routed mpv logs through it (`src/diagnostics.rs`), and added bounded rotating logs (`1 MiB` x 3) + local sanitized panic reports (`src/platform/logging.rs`).
5. **Cryptographically verified updater core:** Implemented pure-Rust FIPS 180-4 SHA-256 + Windows CNG (`System32\bcrypt.dll`) ECDSA P-256 signature verification (`src/platform/updater.rs`) enforcing HTTPS, platform/arch match, SemVer rollback/downgrade protection, safe filename checks, size caps, cancellation, and atomic staging — never executing downloads automatically and remaining honestly unconfigured until a signed release endpoint is provisioned.
6. **Safe portable read-only fallback:** `platform::portable_status()` probes writability atomically before committing to a portable directory and falls back to per-user storage with an explicit user warning rather than crashing.

## 2b. FixPhase 1 Security Hardening Summary
1. **Explicit trusted `yt-dlp` execution (`src/streams/resolver.rs`, `src/auth/vault.rs`):** Removed ambient `PATH` and arbitrary current-working-directory binary lookup (`Command::new("yt-dlp")`). `yt_dlp_fallback` now resolves only a validated canonical `YT_YTDLP_PATH` (absolute, non-CWD, `.exe` on Windows), a bundled sibling beside `current_exe()`, or canonical Unix OS paths (`/usr/bin/yt-dlp`, `/usr/local/bin/yt-dlp`). Serialized Netscape cookie buffers are scrubbed immediately via `auth::scrub_bytes` after `TempCookieJar` creation, and `ChildKillGuard` + `AbortFlagGuard` guarantee subprocess termination and jar cleanup on timeout, error, or Tokio task cancellation.
2. **Authenticated cross-origin redirect isolation & strict URL checks (`src/api/innertube.rs`, `src/api/media_parse.rs`, `src/streams/chunked.rs`):** `InnerTubeSession::post_web` now uses a dedicated `api_http` client blocking redirects across `(scheme, host, port)` origin boundaries or redirects carrying URL credentials. `is_trusted_youtube_https_url`, `parse_player`/`parse_yt_dlp_json`/`parse_captions`, `ytchunk_open`, and `alternate_cdn_host` enforce `Url::parse` HTTPS/no-userinfo/no-control validation and `[a-zA-Z0-9-]` CDN node checks.
3. **Expanded log and UI token redaction (`src/error.rs`):** Extended `redact_secret_tokens` across `__Secure-1PSID*`, `__Secure-3PSID*`, `SID=`, `SIDCC=`, `LSID=`, `OSID=`, `LOGIN_INFO=`, `VISITOR_INFO1_LIVE=`, `SAPISIDHASH`/`SAPISID1PHASH`/`SAPISID3PHASH`, `Bearer `, `X-Goog-Visitor-Id:`, `X-Goog-AuthUser:`, and truncated query secret params (`sig=`, `lsig=`, `signature=`, `key=`) with token-boundary checks preventing prefix re-matching.

## 3. Unsafe Rust & FFI Safety Invariants
All `unsafe` usage is isolated to explicit FFI and low-level memory boundaries (13 modules total):

| Module | `unsafe` Count | Scope & Invariants |
|---|---:|---|
| `src/platform/win_shell.rs` | 121 | Dedicated OS shell worker thread owns the hidden Win32 message HWND, tray icon, SMTC COM interfaces, taskbar COM interface, WTS session notifications, and `RegisterHotKey`. All system DLLs load from System32; COM interfaces are released on drop. |
| `src/mpv/player.rs` | 68 | Dedicated mpv worker thread owns `mpv_handle` and `mpv_render_context`. `mpv_render_context_free` is always called on the GL context before `mpv_terminate_destroy`; C strings are NUL-terminated `CStr`/`CString`. |
| `src/streams/chunked.rs` | 39 | libmpv custom `stream_cb` callbacks catch panics, clamp read lengths to caller-provided buffer sizes, reject null pointers, and drop boxed `StreamHandle` exclusively inside `close_fn`. |
| `src/mpv/ffi.rs` | 37 | Dynamic loading of `libmpv-2.dll` via `libloading`; every symbol is checked non-null before wrapper calls; opaque handle pointers are never dereferenced in Rust. |
| `src/platform/updater.rs` | 24 | Windows CNG `System32\bcrypt.dll` ECDSA P-256 verification wrapped in RAII `AlgGuard`/`KeyGuard` handles so `BCryptDestroyKey` / `BCryptCloseAlgorithmProvider` run on every exit path. |
| `src/render/gl_video.rs` | 15 | OpenGL FBO and texture lifecycle bound strictly to the `eframe` UI/GL thread; textures/FBOs are destroyed on drop or resize. |
| `src/platform/instance.rs` | 12 | Win32 `CreateMutexW` + named pipe IPC with explicit `CloseHandle` cleanup and bounded buffer reads. |
| `src/platform/deeplink.rs` | 7 | User-scoped `HKEY_CURRENT_USER\Software\Classes\yt-rs` registry reads/writes with `RegCloseKey` cleanup; never touches `HKLM` or `https://`. |
| `src/platform/autostart.rs` | 7 | User-scoped `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` entry with quoted executable path and `RegCloseKey` cleanup. |
| `src/platform/window.rs` | 5 | `EnumDisplayMonitors` / `GetMonitorInfoW` with stack-pinned `Vec<MonitorRect>` pointer valid for the synchronous callback duration. |
| `src/platform/mod.rs` | 3 | `GetSystemDirectoryW` bounded UTF-16 buffer + `SetCurrentProcessExplicitAppUserModelID` with static NUL-terminated UTF-16 string. |
| `src/platform/power.rs` | 2 | `SetThreadExecutionState` called with valid `ES_*` flag masks; resets to `ES_CONTINUOUS` on drop. |
| `src/auth/vault.rs` | 1 | Volatile byte zeroization (`std::ptr::write_volatile` + `SeqCst` fence) preventing compiler dead-store elimination of session secrets. |

## 4. Network & Privacy Inventory
- **Default endpoints (only during active user browsing/playback):**
  - `https://www.youtube.com` / `https://youtubei.googleapis.com` (InnerTube API)
  - `https://*.googlevideo.com` (video/audio media streams)
  - `https://i.ytimg.com` / `https://yt3.ggpht.com` (thumbnails & channel avatars)
  - `https://suggestqueries-clients6.youtube.com` (search autocomplete when typing)
  - `https://sponsor.ajay.app` (SponsorBlock hash-prefix lookup when SponsorBlock is enabled; suppressed in Private Session)
- **Strictly opt-in endpoints (disabled by default):**
  - `https://returnyoutubedislikeapi.com` (Return YouTube Dislike; suppressed in Private Session & Safe Mode)
  - `https://sponsor.ajay.app` DeArrow branding API (suppressed in Private Session & Safe Mode)
  - Signed update manifest endpoint (unconfigured by default; no request is ever sent unless configured)
  - Local Discord IPC pipe (`\\.\pipe\discord-ipc-0..9`, disabled by default; cleared in Private Session & Safe Mode)
- **Zero telemetry:** No analytics SDKs, no crash auto-uploaders, no advertising identifiers, no background phone-home pings.

## 5. Reporting Security Issues
Do not open public issues containing active exploit payloads or personal session cookies. Report security issues privately to the repository maintainers with reproduction steps, affected `yt-rs --version` output, and expected vs. observed impact.
