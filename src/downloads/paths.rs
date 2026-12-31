//! Download manager: file-system paths, filename sanitization and
//! destination validation.
//!
//! Every final path is derived from a sanitized stem plus the video id, and
//! partial files are hidden siblings (`.<stem>.<id>.<track>.part`) in the
//! same directory so the final rename is atomic on one filesystem.

use std::path::{Path, PathBuf};

/// Maximum characters kept from a user-visible title stem.
const MAX_STEM_CHARS: usize = 100;
/// Windows reserved device names that must never appear as a bare stem.
const WINDOWS_RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Sanitize a human-visible stem into a component that is safe on Windows
/// and Linux: no separators, no control characters, no reserved names, no
/// trailing dots/spaces, and a bounded character length.
pub fn safe_filename(stem: &str) -> String {
    let mut out = String::with_capacity(stem.len().min(MAX_STEM_CHARS * 4));
    for ch in stem.chars() {
        if out.chars().count() >= MAX_STEM_CHARS {
            break;
        }
        let keep = !ch.is_control()
            && ch != '/'
            && ch != '\\'
            && ch != '<'
            && ch != '>'
            && ch != ':'
            && ch != '"'
            && ch != '|'
            && ch != '?'
            && ch != '*';
        if keep {
            out.push(ch);
        } else {
            out.push(' ');
        }
    }
    // Collapse whitespace runs and strip trailing dots/spaces (Windows).
    let mut collapsed = String::with_capacity(out.len());
    let mut last_space = true;
    for ch in out.chars() {
        if ch.is_whitespace() {
            if !last_space {
                collapsed.push(' ');
                last_space = true;
            }
        } else {
            collapsed.push(ch);
            last_space = false;
        }
    }
    let mut s: String = collapsed.trim().trim_end_matches('.').trim().to_owned();
    if s.is_empty() {
        s = "video".to_owned();
    }
    if is_windows_reserved_stem(&s) {
        s = format!("_{s}");
    }
    s
}

/// Windows reserves the device names below *including any extension*
/// (`CON`, `CON.txt`, `CON.2026` … all collide with the console device), so
/// the check must look at the first dot-separated segment of the stem, not
/// the whole stem (D3 fix for the `CON.2026` KNOWN_ISSUES audit finding).
fn is_windows_reserved_stem(s: &str) -> bool {
    let first_segment = s.split('.').next().unwrap_or("");
    let upper = first_segment
        .trim_end_matches([' ', '.'])
        .to_ascii_uppercase();
    WINDOWS_RESERVED.contains(&upper.as_str())
}

/// File extension for a codec family (best-effort, container-compatible).
pub fn extension_for_codec(codec: &str) -> &'static str {
    match codec {
        "avc1" => "mp4",
        "av01" => "mp4",
        "hevc" | "h265" => "mp4",
        "vp9" => "webm",
        "vp8" => "webm",
        "mp4a" | "aac" => "m4a",
        "opus" => "opus",
        "flac" => "flac",
        "mp3" => "mp3",
        "vorbis" => "ogg",
        _ => "bin",
    }
}

/// Per-profile managed downloads directory (`downloads/<profile_id>`).
pub fn profile_downloads_dir(downloads_dir: &Path, profile_id: i64) -> PathBuf {
    downloads_dir.join(profile_id.to_string())
}

/// Validate and normalize an external destination. Returns the canonical
/// parent directory plus a safe file stem.
pub fn validate_external_destination(
    dir: &Path,
    file_name: &str,
) -> Result<(PathBuf, String), String> {
    if !dir.is_absolute() {
        return Err("destination directory must be an absolute path".to_owned());
    }
    let meta =
        std::fs::metadata(dir).map_err(|_| "destination directory does not exist".to_owned())?;
    if !meta.is_dir() {
        return Err("destination path is not a directory".to_owned());
    }
    // Reject a symlinked directory: the canonical target may move after the
    // user picked it, silently relocating written files.
    if dir.is_symlink() {
        return Err("destination directory must not be a symbolic link".to_owned());
    }
    if file_name.trim().is_empty() {
        return Err("destination file name must not be empty".to_owned());
    }
    if file_name.contains('/') || file_name.contains('\\') || file_name.contains('\0') {
        return Err("destination file name must not contain path separators".to_owned());
    }
    let stem = safe_filename(file_name);
    let canonical = std::fs::canonicalize(dir)
        .map_err(|_| "destination directory could not be resolved".to_owned())?;
    // D3: Windows `canonicalize` returns a verbatim `\\?\C:\...` path. Plain
    // drive paths stay fully usable without the prefix and downstream tools
    // (FFmpeg command lines, libmpv URIs) are known-good with them, so strip
    // it (UNC and exotic forms are kept verbatim — they need it).
    let canonical = strip_windows_verbatim(canonical);
    // D3: an existing finalized file of this stem in this folder means a
    // second export would silently overwrite (or half-append to) the first
    // — require an explicit new name instead (the `.part` lifecycle never
    // touches foreign files).
    if let Some(existing) = conflicting_export(&canonical, &stem) {
        let shown = existing
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| stem.clone());
        return Err(format!(
            "a file named \"{shown}\" already exists in that folder; choose a different name"
        ));
    }
    Ok((canonical, stem))
}

/// Strip the Windows verbatim (`\\?\`) prefix from a plain drive path.
///
/// `std::fs::canonicalize` on Windows returns `\\?\C:\dir` (verbatim) paths.
/// Those work for most Win32 callers but are *not* what the folder picker
/// showed the user and are unverified against live libmpv / FFmpeg; a plain
/// `C:\dir` path is identical for the filesystem and known-good with them.
/// `\\?\UNC\server\share` becomes `\\server\share`. Anything else keeps the
/// prefix (only the prefixed form is safe for very long / exotic paths).
/// Applied on Windows at runtime; the pure string logic is tested on all
/// platforms.
fn strip_windows_verbatim(path: PathBuf) -> PathBuf {
    let s = path.to_string_lossy().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let mut chars = rest.chars();
        if let (Some(drive), Some(':'), Some('\\')) = (chars.next(), chars.next(), chars.next())
            && drive.is_ascii_alphabetic()
        {
            return PathBuf::from(rest);
        }
    }
    path
}

/// Whether an existing file in `dir` collides with a finalized export of
/// `stem` (video/audio track files or a merged container).
fn conflicting_export(dir: &Path, stem: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.is_empty() || name.starts_with('.') {
            // Hidden files: our own `.part`/`.merge.part` lifecycle never
            // collides with a finalized export.
            continue;
        }
        let is_ours = name.contains(".video.")
            || name.contains(".audio.")
            || matches!(
                name.strip_prefix(&format!("{stem}.")),
                Some(ext) if matches!(ext, "mp4" | "mkv" | "webm" | "m4a")
            );
        if is_ours && (name.starts_with(&format!("{stem}.")) || name == stem) {
            return Some(entry.path());
        }
    }
    None
}

/// Remove one download's files. Returns a readable reason for every file
/// that could not be removed (missing files are fine — they are already
/// gone); `Ok(())` means every owned file is gone from disk.
pub fn remove_track_files(final_paths: &[PathBuf]) -> Result<(), String> {
    let mut failures: Vec<String> = Vec::new();
    for path in final_paths {
        let mut last_err: Option<std::io::Error> = None;
        // Bounded retry: a file handle can lag its release by milliseconds
        // (mpv stop, engine task winding down) and Windows reports that as
        // a sharing violation — retry briefly instead of failing at once.
        for _ in 0..REMOVE_ATTEMPTS {
            match std::fs::remove_file(path) {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    // Missing = already gone; nothing to clean.
                    last_err = None;
                    break;
                }
                Err(err) => {
                    last_err = Some(err);
                    std::thread::sleep(REMOVE_RETRY_DELAY);
                }
            }
        }
        if let Some(err) = last_err {
            let shown = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string_lossy().to_string());
            failures.push(format!("\"{shown}\": {}", classify_io_error(&err).1));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

/// Attempts (and delay between them) for removing one owned file whose
/// handles may not be released yet.
const REMOVE_ATTEMPTS: usize = 4;
const REMOVE_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

/// Classify an I/O failure for honest reporting.
pub fn classify_io_error(err: &std::io::Error) -> (&'static str, String) {
    let is_disk_full = matches!(err.kind(), std::io::ErrorKind::StorageFull)
        || (cfg!(windows) && matches!(err.raw_os_error(), Some(112 | 39)));
    if is_disk_full {
        return (
            "disk_full",
            "the destination disk is full; free space and retry".to_owned(),
        );
    }
    if matches!(err.kind(), std::io::ErrorKind::PermissionDenied) {
        return (
            "destination_io",
            "permission denied writing to the destination".to_owned(),
        );
    }
    ("destination_io", format!("file write failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_filename_strips_dangerous_characters() {
        assert_eq!(
            safe_filename("What?! A <bogus> title: \"x\""),
            "What ! A bogus title x"
        );
        assert_eq!(safe_filename("con"), "_con"); // Windows reserved
        assert_eq!(safe_filename("COM1 ."), "_COM1");
        assert_eq!(safe_filename("trailing dots... "), "trailing dots");
        assert_eq!(safe_filename("  spaced   out  "), "spaced out");
        assert_eq!(safe_filename("a/b\\c"), "a b c");
        assert_eq!(safe_filename(""), "video");
        assert_eq!(safe_filename("\u{7}/\u{8}"), "video");
        let long = "x".repeat(500);
        assert_eq!(safe_filename(&long).chars().count(), MAX_STEM_CHARS);
        // Non-ASCII titles survive (Devanagari, CJK).
        assert_eq!(safe_filename("मार्केट क्रैश"), "मार्केट क्रैश");
    }

    #[test]
    fn extensions_map_codecs() {
        assert_eq!(extension_for_codec("avc1"), "mp4");
        assert_eq!(extension_for_codec("vp9"), "webm");
        assert_eq!(extension_for_codec("opus"), "opus");
        assert_eq!(extension_for_codec("unknown"), "bin");
    }

    #[test]
    fn external_destination_validation_rejects_bad_input() {
        let tmp = tempdir("dl-dest");
        let rel = Path::new("relative/dir");
        assert!(validate_external_destination(rel, "file").is_err());
        assert!(validate_external_destination(&tmp.join("missing"), "file").is_err());
        assert!(validate_external_destination(&tmp, "").is_err());
        assert!(validate_external_destination(&tmp, "a/b").is_err());
        assert!(validate_external_destination(&tmp, "a\\b").is_err());
        let (dir, stem) =
            validate_external_destination(&tmp, "My Video!").expect("valid destination");
        assert_eq!(dir, strip_windows_verbatim(tmp.canonicalize().unwrap()));
        assert_eq!(stem, "My Video!");
    }

    #[test]
    fn io_errors_classify_enospc_and_permissions() {
        #[cfg(unix)]
        let (disk_full_code, denied_code) = (28, 13); // ENOSPC / EACCES
        #[cfg(windows)]
        let (disk_full_code, denied_code) = (112, 5); // ERROR_DISK_FULL / ERROR_ACCESS_DENIED
        let enospc = std::io::Error::from_raw_os_error(disk_full_code);
        let (kind, _) = classify_io_error(&enospc);
        assert_eq!(kind, "disk_full");
        let eacces = std::io::Error::from_raw_os_error(denied_code);
        let (kind2, _) = classify_io_error(&eacces);
        assert_eq!(kind2, "destination_io");
    }

    // ---- D3 regressions ---------------------------------------------------

    #[test]
    fn reserved_stems_with_dots_are_caught() {
        // Windows reserves the device name *with any extension* — the old
        // whole-stem check let `CON.2026` and friends through.
        assert_eq!(safe_filename("CON.2026"), "_CON.2026");
        assert_eq!(safe_filename("con.s01.e05"), "_con.s01.e05");
        assert_eq!(safe_filename("COM1.something"), "_COM1.something");
        assert_eq!(safe_filename("lpt9.mkv"), "_lpt9.mkv");
        assert_eq!(safe_filename("aux.tar.gz"), "_aux.tar.gz");
        assert_eq!(safe_filename("NUL.2026.12.31"), "_NUL.2026.12.31");
        // Plain reserved names keep working.
        assert_eq!(safe_filename("con"), "_con");
        assert_eq!(safe_filename("COM1 ."), "_COM1");
        // Non-reserved stems with dots are untouched.
        assert_eq!(safe_filename("My video.2026"), "My video.2026");
        assert_eq!(safe_filename("documentary.pt.1"), "documentary.pt.1");
    }

    #[test]
    fn verbatim_prefix_is_stripped_from_plain_drive_paths() {
        // Pure string logic (tested everywhere, applied on Windows).
        assert_eq!(
            strip_windows_verbatim(PathBuf::from(r"\\?\C:\Users\me\Videos")).to_string_lossy(),
            r"C:\Users\me\Videos"
        );
        assert_eq!(
            strip_windows_verbatim(PathBuf::from(r"\\?\UNC\server\share\vids")).to_string_lossy(),
            r"\\server\share\vids"
        );
        // Already-plain paths are untouched.
        assert_eq!(
            strip_windows_verbatim(PathBuf::from(r"C:\Users\me\Videos")).to_string_lossy(),
            r"C:\Users\me\Videos"
        );
        assert_eq!(
            strip_windows_verbatim(PathBuf::from("/home/me/videos")).to_string_lossy(),
            "/home/me/videos"
        );
    }

    #[test]
    fn external_destination_rejects_existing_export_of_same_stem() {
        let tmp = tempdir("dl-clash");
        // `safe_filename("My Export!")` keeps the exclamation mark.
        std::fs::write(tmp.join("My Export!.mp4"), b"old").unwrap();
        let err = validate_external_destination(&tmp, "My Export!").expect_err("must refuse");
        assert!(err.contains("already exists"), "unexpected error: {err}");
        // A foreign file that merely shares the prefix is not ours to guard.
        std::fs::remove_file(tmp.join("My Export!.mp4")).unwrap();
        std::fs::write(tmp.join("My Export!.notes.txt"), b"mine").unwrap();
        assert!(validate_external_destination(&tmp, "My Export!").is_ok());
        // Track-shaped leftovers also guard (kept files after a
        // record-only removal).
        std::fs::remove_file(tmp.join("My Export!.notes.txt")).unwrap();
        std::fs::write(tmp.join("My Export!.video.webm"), b"old").unwrap();
        assert!(validate_external_destination(&tmp, "My Export!").is_err());
        // Hidden `.part` lifecycle files never block a fresh export.
        std::fs::remove_file(tmp.join("My Export!.video.webm")).unwrap();
        std::fs::write(tmp.join(".My Export!.1.video.part"), b"partial").unwrap();
        assert!(validate_external_destination(&tmp, "My Export!").is_ok());
    }

    #[test]
    fn remove_track_files_treats_missing_as_gone_and_reports_failures() {
        let tmp = tempdir("dl-rm");
        // Missing files are already gone: not a failure.
        assert!(remove_track_files(&[tmp.join("nope.mp4")]).is_ok());
        // Real files are removed.
        let f = tmp.join("a.video.webm");
        std::fs::write(&f, b"x").unwrap();
        assert!(remove_track_files(&[f]).is_ok());
        assert!(!tmp.join("a.video.webm").exists());
        // A permission failure is reported (never silently swallowed).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let f2 = tmp.join("b.audio.opus");
            std::fs::write(&f2, b"x").unwrap();
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o555)).unwrap();
            let res = remove_track_files(std::slice::from_ref(&f2));
            assert!(res.is_err(), "permission failure must be reported");
            let msg = res.unwrap_err();
            assert!(msg.contains("b.audio.opus"), "reason names the file: {msg}");
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).unwrap();
            // After fixing the cause, retry succeeds (recovery).
            assert!(remove_track_files(&[f2]).is_ok());
        }
    }

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yt-rs-dl-paths-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
