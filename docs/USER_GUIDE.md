# yt-rs User Guide

`yt-rs` is a native Windows desktop YouTube client built in Rust using `eframe`/`egui` and `libmpv`. It is an independent, unofficial client and is not affiliated with or endorsed by Google or YouTube.

## 1. Installation & Portable Mode

### Standard Per-User Installer (`yt-rs-<version>-windows-x64-setup.exe`)
- Installs per-user under `%LOCALAPPDATA%\Programs\yt-rs` (no administrator elevation required).
- Stores local data under `%LOCALAPPDATA%\yt-rs` (separated into data, config, cache, backups, and logs).
- Creates Start Menu shortcuts (including a **Safe Mode** shortcut) and an optional Desktop shortcut.

### Portable Archive (`yt-rs-<version>-windows-x64-portable.zip`)
1. Extract the entire `.zip` archive into a writable folder.
2. Keep `yt-rs.exe` and `libmpv-2.dll` together in the same directory.
3. By default, the portable archive contains an empty `portable.txt` marker file so local data is stored in `.\yt-rs-data\`.
4. You can also select portable paths via CLI:
   - `yt-rs.exe --portable`
   - `yt-rs.exe --portable-dir "D:\MyData\yt-rs-data"`
5. If a portable directory is read-only, `yt-rs` automatically falls back to `%LOCALAPPDATA%\yt-rs` and displays a warning notice.

## 2. Navigation and controls

- Use the menu at the upper left to collapse the sidebar on wider windows. Narrow windows switch to icons. Hover to read a destination or use Tab and Enter. The upper group opens YouTube destinations. The lower group opens data on this device.
- Press Ctrl+F to search. Use Up or Down to choose a suggestion and Enter to submit. Paste a YouTube link directly into the field or use the clipboard button.
- Open **Account** to sign in, choose a local profile, pin the window, change hardware decoding or start a private session. A local profile is separate from Google sign-in.
- Open **Settings** and type a category or option such as 'tray', 'motion' or 'Discord' to narrow the categories. Use Settings for appearance, window controls, power, notifications, integrations, shortcuts and updates. Follow system is the initial theme. **Reduce motion** disables the animated sidebar and control fades.
- Use **Storage and privacy** for profiles, local filters, library preferences, import, export and backup.
- On Watch, choose **Playback** for quality, audio tracks, captions, volume and speed. **Advanced** contains devices, screenshots, buffering, power and video options. Open **Stats** for decoder and network details.
- Use **Theater** to move recommendations below the player. In fullscreen, move the pointer or press Tab to reveal the controls. Press Escape to return. Drag a queue thumbnail or a local collection's row number onto another row to reorder. The move buttons also work across page boundaries.
- When browsing during playback, select **Video** on the bottom bar for live mini-player video. Select it again for the lower-power controls-only view. The app remembers this choice. Click the video or **Return to Watch** to go back. PiP and audio-only take priority.

### Features
- **Browse & Search:** Home, Subscriptions, Music, Gaming, Live, Podcasts, History, Watch Later, autocomplete suggestions, search filters, channels, playlists, and Shorts.
- **Native Playback:** Hardware-accelerated `libmpv` playback, adaptive bitrate & quality selector, audio language & device selection, captions/subtitles, chapters, speed/volume/loudnorm, HDR tone mapping, Picture-in-Picture (PiP), and Audio-Only background playback.
- **Local Library & Profiles:** Multi-profile SQLite library with local watch history, resume positions, local subscriptions & groups, playlists, Watch Later, Favorites, content filters, JSON/CSV import & export, and SQLite backup/restore.
- **Desktop Integrations:** Windows SMTC media controls, system tray, taskbar progress, display sleep prevention, pause on screen lock, customizable shortcuts, optional global hotkeys, optional user-scoped `yt-rs://` protocol handler, and optional Discord Rich Presence (disabled by default).

## 3. Privacy, Accounts & Credentials
- **No Telemetry:** `yt-rs` sends zero analytics, crash telemetry, or tracking pings.
- **Optional Sign-In:** Signing in uses an isolated WebView2 login window and stores session tokens in **Windows Credential Manager** (OS keyring) — never in plaintext config files or portable data folders.
- **Private Session:** Toggle Private Session in Account or launch with `yt-rs.exe --private` to suppress local watch/search history writes, external enrichment lookups, Discord RPC, and video titles in the window titlebar.
- **Opt-In External APIs:** SponsorBlock (skip segments), Return YouTube Dislike, and DeArrow are configurable; RYD and DeArrow are strictly opt-in.

## 4. Recovery, Safe Mode & Diagnostics
- **Safe Mode (`yt-rs.exe --safe-mode`):** Starts with hardware decoding, interpolation, SMTC, tray, global hotkeys, notifications, Discord RPC, RYD/DeArrow, and custom shortcuts disabled **for that session only** without modifying your saved settings.
- **Export Sanitized Diagnostics:** Click **Export Sanitized Diagnostics** in *Settings > About and updates*, or run `yt-rs.exe --export-diagnostics`. Output is a local text report containing build info, playback configuration, and recent sanitized logs with URLs, cookies, and auth tokens redacted. Crash reports (`crash-*.txt`) are stored locally in your `logs` folder and are never uploaded automatically.

## 5. Useful CLI Flags
```text
yt-rs.exe [URL | VIDEO_ID | yt-rs://URI | SEARCH_QUERY]
  --pip                        Open in Picture-in-Picture mode
  --minimized                  Start minimized / hidden to tray
  --profile <ID|NAME>          Start with a specific local profile
  --private                    Start in Private Session
  --safe-mode                  Recovery mode (preserves saved settings)
  --portable                   Store data beside yt-rs.exe
  --portable-dir <PATH>        Store data in a custom directory
  --export-diagnostics         Write sanitized diagnostic report and exit
  --cleanup-user-registrations Remove HKCU startup & yt-rs:// registrations
  --version / --help           Print version metadata or usage
```

## 6. Troubleshooting
- **`libmpv-2.dll` missing or failed to load:** Ensure 64-bit `libmpv-2.dll` sits directly beside `yt-rs.exe` and that you extracted the archive instead of running inside the ZIP viewer.
- **Black video, GPU stutter, or driver crash:** Launch `yt-rs.exe --safe-mode` or turn off Hardware decoding in Account.
- **Google sign-in window does not open:** Ensure Microsoft Edge WebView2 Runtime is installed (included by default on Windows 11 and modern Windows 10).
- **Windows SmartScreen warning on unsigned builds:** Alpha/internal builds without an Authenticode certificate trigger SmartScreen. Always verify downloads against `SHA256SUMS.txt` before running.
- **Clean Uninstall:** Run the Windows uninstaller (or `yt-rs.exe --cleanup-user-registrations` for portable installs). By default, uninstalling keeps `%LOCALAPPDATA%\yt-rs` unless you explicitly opt in to delete it during uninstall.
