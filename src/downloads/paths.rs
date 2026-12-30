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
    let upper = s.to_ascii_uppercase();
    if WINDOWS_RESERVED.contains(&upper.as_str()) {
        s = format!("_{s}");
    }
    s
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

/// Hidden partial sibling used during transfer (same filesystem so the
/// finalize rename is atomic).
pub fn partial_path(final_path: &Path) -> Option<PathBuf> {
    let name = final_path.file_name()?.to_string_lossy().to_string();
    let parent = final_path.parent()?;
    Some(parent.join(format!(".{name}.part")))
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
    Ok((canonical, stem))
}

/// Remove one download's files (best-effort) — final tracks plus any
/// leftover partial file.
pub fn remove_track_files(final_paths: &[PathBuf]) {
    for path in final_paths {
        if let Some(partial) = partial_path(path) {
            let _ = std::fs::remove_file(&partial);
        }
        let _ = std::fs::remove_file(path);
    }
}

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
    fn partial_paths_are_hidden_siblings() {
        let dir = Path::new("/tmp/d");
        let final_path = dir.join("video.mp4");
        assert_eq!(
            partial_path(&final_path).unwrap(),
            dir.join(".video.mp4.part")
        );
        assert!(partial_path(final_path.as_path()).is_some());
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
        assert_eq!(dir, tmp.canonicalize().unwrap());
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

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yt-rs-dl-paths-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
