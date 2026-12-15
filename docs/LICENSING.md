# yt-rs Licensing, Clean-Room Boundary & Compliance Audit

## 1. Clean-Room Boundary (`ytm-rs` Reference Isolation)
- The `reference/` directory contains a read-only mirror of upstream `ytm-rs` (`GPL-3.0-only`).
- Verification confirms:
  - `Cargo.toml` defines `yt-rs` as a standalone workspace package with zero path dependencies on `reference/`.
  - No files from `reference/` are compiled, included, or packaged into `yt-rs`.
  - All `yt-rs` Rust source files, UI views, SQLite schemas, platform shell integrations, and packaging scripts are original clean-room implementations.
- `yt-rs` original source code is licensed under **MIT OR Apache-2.0** (see root `/LICENSE`).

## 2. Critical Distribution Blocker: `libmpv-2.dll` / FFmpeg License
- `yt-rs` dynamically loads `libmpv-2.dll` at runtime and bundles `libmpv-2.dll` inside Windows release packages (`yt-rs-<ver>-windows-x64-portable.zip` and `yt-rs-<ver>-windows-x64-setup.exe`).
- **License impact:**
  - Most prebuilt Windows `libmpv-2.dll` binaries (including popular `shinchiro/mpv-winbuild-cmake` builds compiled with `--enable-gpl` FFmpeg components such as `libx264`/`libx265`) are licensed under **GPL-2.0-or-later** or **GPL-3.0-or-later**.
  - Distributing a combined package containing a GPL-licensed `libmpv-2.dll` requires satisfying GPL obligations for the distributed bundle (including corresponding source availability, license text inclusion, and GPL-compatible effective terms — note that MIT/Apache-2.0 is compatible with GPLv3, while Apache-2.0 alone is not compatible with GPLv2-only; dual-licensing `yt-rs` as `MIT OR Apache-2.0` remains GPLv2+ and GPLv3+ compatible via the MIT option).
  - Alternatively, building/sourcing a verified **LGPL-2.1-or-later** `libmpv-2.dll` (built with `--enable-lgpl` and no GPL FFmpeg codecs/filters) avoids viral GPL obligations while still requiring LGPL notice, dynamic linking (already satisfied via `libloading`), and corresponding `libmpv`/FFmpeg source disclosure.
- **Release Gate (OPEN BLOCKER before public distribution):** Before publishing any public binary release, maintainers MUST:
  1. Record the exact upstream build URL, build date, compiler flags, license (`GPL` vs `LGPL`), and SHA-256 of the bundled `libmpv-2.dll`.
  2. Include the corresponding GPL/LGPL full license text and source offer in the release bundle (`THIRD_PARTY_NOTICES.txt` + `LICENSE`).
  3. Update `scripts/build_release.ps1` / `.github/workflows/release.yml` with the pinned `libmpv-2.dll` SHA-256.

## 3. Rust Dependency Inventory (`Cargo.lock`)
Audited directly from `Cargo.lock`:
- **Total external crate instances:** 578 (`579` packages including `yt-rs`)
- **Unique external crate names:** 511
- **Duplicate crate names:** 51 (primarily transitive Win32/proc-macro versions pulled by `eframe`, `wry`, `tao`, `reqwest`, and `keyring`, such as `windows-sys` x6, `syn` x3, `toml_edit` x3, `windows-targets` x3)
- **Git / unknown-registry dependencies:** 0 (100% crates.io with locked SHA-256 checksums)
- **Policy enforcement:** `/deny.toml` allows only permissive / weak-copyleft OSI-approved licenses (`MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `BSL-1.0`, `CC0-1.0`, `Unlicense`, `Unicode-3.0`, `Unicode-DFS-2016`, `MPL-2.0`, `CDLA-Permissive-2.0`) and denies wildcard versions, unknown registries, and git sources.
- **Pending Windows execution:** Running `cargo audit` and `cargo deny check` via `./scripts/audit_deps.ps1 -StrictTools` on a networked Windows host/CI runner is required before any public release to verify live RustSec advisories and transitive crate license metadata.

## 4. Platform & Service Disclaimer
- `yt-rs` is an independent, unofficial desktop client that communicates with YouTube's public web/InnerTube endpoints and optional third-party community APIs (SponsorBlock, Return YouTube Dislike, DeArrow).
- `yt-rs` is not affiliated with, sponsored by, or endorsed by Google LLC or YouTube.
- Users are responsible for complying with applicable service terms and local laws when using the software. Upstream YouTube endpoint or signature changes may break stream resolution without notice.
