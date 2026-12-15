yt-rs — Windows x64 Portable Package Guide
==========================================

Quick Start
-----------
1. Extract this entire archive to any writable folder (do not run yt-rs.exe
   directly from inside a compressed .zip preview window).
2. Keep `yt-rs.exe` and `libmpv-2.dll` together in the same folder.
3. Double-click `yt-rs.exe` to launch.

Portable Data Mode vs. Standard Mode
------------------------------------
- By default, this portable archive includes an empty `portable.txt` marker
  file next to `yt-rs.exe`. While `portable.txt` is present, yt-rs stores
  its local SQLite library, settings, caches, backups, and logs inside
  `.\yt-rs-data\` beside the executable.
- You can also force portable mode via CLI:
    yt-rs.exe --portable
    yt-rs.exe --portable-dir "D:\MyFolder\yt-rs-data"
- If the portable folder is on a read-only drive or lacks write permissions,
  yt-rs safely falls back to your standard per-user directory
  (`%LOCALAPPDATA%\yt-rs`) and shows a startup notice instead of crashing.
- To switch to standard per-user storage permanently, delete `portable.txt`.

Security Note (Sign-In Credentials)
-----------------------------------
Optional Google/YouTube sign-in session credentials are ALWAYS stored in
Windows Credential Manager (OS keyring) — never written in plaintext inside
the portable data folder. If you move a portable folder to another PC, sign
in again on that machine.

Recovery & Diagnostics
----------------------
- Safe Mode (disables hardware decoding & optional desktop integrations
  without overwriting saved preferences):
    yt-rs.exe --safe-mode
- Export a secret-free diagnostic bundle:
    yt-rs.exe --export-diagnostics
- Remove user-scoped startup or yt-rs:// protocol registrations:
    yt-rs.exe --cleanup-user-registrations

Licenses & Native Dependencies
------------------------------
See `LICENSE` and `THIRD_PARTY_NOTICES.txt` in this folder for full license
terms, including `libmpv-2.dll` / FFmpeg license notices.
