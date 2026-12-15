# Security Summary

During Phase 8, a security and safety audit of `yt-rs` identified and remediated four concrete attack-surface issues, added secret-free logging/crash/diagnostic reporting, and built a cryptographically verified update pipeline with zero new crate dependencies:

1. **Windows System DLL Search-Order Hijacking Prevention (`src/platform/mod.rs`, `src/platform/win_shell.rs`, `src/platform/updater.rs`):** System DLLs (`combase.dll`, `wtsapi32.dll`, `bcrypt.dll`) were previously loaded by bare filename (`Library::new("combase.dll")`), allowing a planted DLL next to `yt-rs.exe` in a Downloads or portable folder to execute arbitrary code. Added `platform::load_system32_library()` resolving `%SystemRoot%\System32` via `GetSystemDirectoryW` and migrated all Windows system DLL loads to absolute System32 paths.
2. **HTTPS-to-HTTP Redirect Downgrade Prevention (`src/api/innertube.rs`):** Replaced default HTTP redirect handling with a custom `reqwest::redirect::Policy` capping hops at 5 and blocking any redirect to a non-`https` scheme in non-test builds.
3. **Release-Build Plain HTTP Stream Registration Hardening (`src/streams/chunked.rs`):** Gated plain `http://` acceptance in `StreamRegistry::register` strictly behind `cfg!(test)` so release binaries only accept `https://` media streams.
4. **Log, Crash Report & Diagnostic Secret Sanitization (`src/error.rs`, `src/diagnostics.rs`, `src/platform/logging.rs`):** Upgraded error/log sanitization (`sanitize_log_text`) to redact inline signed playback URLs (`http(s)://...`) and authentication cookies/headers (`SAPISID=`, `__Secure-1PAPISID=`, `__Secure-3PAPISID=`, `Authorization:`, `Cookie:`, `Set-Cookie:`), routed `libmpv` log messages through it, and introduced size-bounded rotating logs (`1 MiB` x 3) + local sanitized panic reports and diagnostic bundle exports.
5. **Cryptographically Verified Updater Core (`src/platform/updater.rs`):** Implemented pure-Rust FIPS 180-4 SHA-256 and Windows CNG (`System32\bcrypt.dll`) ECDSA P-256 signature verification enforcing HTTPS, target platform/arch validation, SemVer rollback/downgrade protection, safe filename validation, bounded streaming downloads with cancellation, and SHA-256 verification prior to atomic staging — never auto-executing downloads and staying honestly unconfigured until a signed release endpoint is configured.

---

## PoC Verification

> **Verification Status:** Verified live on Windows x64 (`cargo fmt --check` `0`, `cargo check --locked` `0`, `cargo clippy --locked --all-targets -- -D warnings` `0` warnings, `cargo test --locked` **`110 passed; 0 failed; 0 ignored`**, `cargo build --locked` `0`), including live Windows CNG (`System32\bcrypt.dll`) ECDSA P-256 keygen/sign/verify/tamper/rollback and loopback artifact staging tests. Below are the exact verification traces for each fix:

### 1. System32-Pinned DLL Loading (`combase.dll`, `wtsapi32.dll`, `bcrypt.dll`)
- **Attack Vector:** Placing a malicious `combase.dll` or `wtsapi32.dll` beside `yt-rs.exe` in an extracted portable or Downloads folder.
- **Verification Trace:**
  1. `src/platform/mod.rs::load_system32_library(dll_name)` queries `GetSystemDirectoryW` into a bounded stack buffer and constructs `<System32>\<dll_name>`.
  2. `src/platform/win_shell.rs` (SMTC COM init & WTS session notification registration) and `src/platform/updater.rs` (CNG ECDSA verification) call `crate::platform::load_system32_library(...)` instead of `Library::new("<bare>.dll")`.
  3. Because an absolute System32 path is passed to `LoadLibrary`, the application directory is never searched for those system DLLs.

### 2. HTTPS-to-HTTP Redirect Downgrade Block
- **Attack Vector:** A MITM or compromised upstream endpoint responding to an `https://` InnerTube/enrichment/update request with `302 Found` -> `Location: http://...`.
- **Verification Trace:**
  1. `src/api/innertube.rs::build_http_client()` configures `reqwest::redirect::Policy::custom(...)`.
  2. If `attempt.previous().len() >= 5`, redirect stops (`attempt.stop()`).
  3. If `!cfg!(test) && attempt.url().scheme() != "https"`, redirect returns `attempt.error("blocked non-HTTPS redirect")`, aborting the downgrade before any plaintext request is sent.

### 3. Release-Build Plain HTTP `ytchunk://` Rejection
- **Attack Vector:** Passing an `http://` media stream URL into `StreamRegistry::register`.
- **Verification Trace:**
  1. `src/streams/chunked.rs::StreamRegistry::register` checks `url.starts_with("https://") || (cfg!(test) && url.starts_with("http://"))`.
  2. In release/production builds (`!cfg!(test)`), any `http://` stream URL is immediately rejected before entering the chunked range reader.

### 4. Inline Signed URL & Auth Cookie Redaction in Logs/Diagnostics
- **Attack Vector:** Signed `googlevideo.com` URLs or `SAPISID` / `Authorization` / `Cookie` values appearing in `libmpv` diagnostics, panic payloads, or exported diagnostic bundles.
- **Verification Trace:**
  1. `src/error.rs::sanitize_log_text` scans tokens and replaces any `http://`/`https://` substring with `[redacted-url]` and strips values following `SAPISID=`, `__Secure-1PAPISID=`, `__Secure-3PAPISID=`, `HSID=`, `SSID=`, `APISID=`, `Authorization:`, `Cookie:`, and `Set-Cookie:` with `[redacted]`.
  2. Verified by unit tests `error::tests::redacts_inline_signed_urls_and_auth_cookies_in_logs` and `platform::logging::tests::rotates_logs_and_sanitizes_diagnostic_export`.

### 5. Updater Tampered Signature, Downgrade & Path-Traversal Rejection
- **Attack Vector:** Serving an unsigned/tampered manifest, rolling back from `0.2.0` to `0.1.0`, or injecting `../evil.exe` in `artifact_name`.
- **Verification Trace:**
  1. `src/platform/updater.rs::validate_manifest` enforces ECDSA P-256 signature verification over `UpdateManifest::canonical_payload()`, target OS/arch match, HTTPS artifact URL, `is_safe_artifact_name` (rejecting path separators, `..`, and disallowed extensions), bounded artifact size, and strict SemVer comparison (`target > current`).
  2. `stage_verified_artifact` verifies streaming byte count and pure-Rust FIPS 180-4 SHA-256 before atomic rename and never spawns or executes the downloaded file.
  3. Verified by unit tests `sha256_matches_nist_vectors`, `rejects_unsafe_artifact_names_and_unconfigured_updater`, and `windows_cng_ecdsa_p256_accepts_valid_and_rejects_tampered_or_rollback` (Windows CNG end-to-end keygen + sign + tamper + rollback test).
