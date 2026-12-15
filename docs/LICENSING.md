# yt-rs Licensing, Clean-Room Boundary & Compliance Audit

## 1. Clean-Room Boundary (`ytm-rs` Reference Isolation)
- The `reference/` directory contains a read-only mirror of upstream `ytm-rs` (`GPL-3.0-only`).
- Verification confirms:
  - `Cargo.toml` defines `yt-rs` as a standalone workspace package with zero path dependencies on `reference/`.
  - No files from `reference/` are compiled, included, or packaged into `yt-rs`.
  - All `yt-rs` Rust source files, UI views, SQLite schemas, platform shell integrations, and packaging scripts are original clean-room implementations.
- `yt-rs` original source code is licensed under **MIT OR Apache-2.0** (see root `/LICENSE`).

## 2. Critical Distribution Blocker: `libmpv-2.dll` / FFmpeg License

### Phase 9 Windows x64 evidence (2026-12-15)

The pinned DLL is 123,267,584 bytes with SHA-256 `0cdea144d82472c0fa7b74e6184d30cbea123d2bcad9f4f8dec9bded4fccb62a`. Its embedded strings identify mpv v0.42.0-269-gafd386480, built Dec 10 2026 00:31:08, and FFmpeg N-129782-ga08586ab6.

The 32,156,873-byte archive matched the GitHub release digest `9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5`. Streaming its DLL through SHA-256 reproduced the pinned hash. [Upstream archive](https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/mpv-dev-x86_64-20261210-git-afd386480c.7z) · [Build run](https://github.com/shinchiro/mpv-winbuild-cmake/actions/runs/48435676886)

The tag points to commit `75033c1e5b207aee88d0c44a5839331ba64dfb5d`. Its FFmpeg configure arguments include `--enable-gpl`, `--enable-version3`, `--enable-libx264` and `--enable-libx265`. Treat this as a GPL-enabled build. Release review still needs the complete corresponding source, dependency revisions, build instructions, licenses and distribution terms. [Tagged recipe](https://github.com/shinchiro/mpv-winbuild-cmake/blob/75033c1e5b207aee88d0c44a5839331ba64dfb5d/packages/ffmpeg.cmake)

### Distribution checklist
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
- The Rust manifest now declares the existing MIT OR Apache-2.0 terms. The only extra license allowance is scoped to epaint_default_fonts 0.37.0 for OFL-1.1 and Ubuntu-font-1.0. The package notices include the font texts supplied by that crate. The sidebar and transport line drawings are original.
- The Windows audit result and remaining native binary provenance gap are recorded in [the phase report](PHASE9.md). Repeat the audit for each release.

## 4. Platform & Service Disclaimer
- `yt-rs` is an independent, unofficial desktop client that communicates with YouTube's public web/InnerTube endpoints and optional third-party community APIs (SponsorBlock, Return YouTube Dislike, DeArrow).
- `yt-rs` is not affiliated with, sponsored by, or endorsed by Google LLC or YouTube.
- Users are responsible for complying with applicable service terms and local laws when using the software. Upstream YouTube endpoint or signature changes may break stream resolution without notice.
