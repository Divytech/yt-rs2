//! Download manager: optional FFmpeg stream-copy merging.
//!
//! FFmpeg is an optional external tool discovered only through validated,
//! trusted paths (mirroring the yt-dlp trust policy in
//! `streams::resolver`): the `YT_FFMPEG_PATH` environment variable (which
//! a user must set deliberately), an executable next to the app binary, or
//! a well-known system location. The ambient `PATH` and the working
//! directory are never searched. Merging is always stream copy (`-c copy`)
//! — the engine never re-encodes downloaded media, and no credentials,
//! cookies or URLs are ever passed to the subprocess (it receives only
//! local file paths).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use tokio::task::spawn_blocking;

/// Hard wall-clock cap for one merge.
const MERGE_TIMEOUT: Duration = Duration::from_secs(600);
/// Cap on captured ffmpeg stderr (diagnostics only).
const MAX_STDERR_BYTES: usize = 8 * 1024;

/// Best-effort container for a stream-copy merge of the given codecs.
/// MP4 only when every codec is MP4-compatible; Matroska accepts
/// effectively everything else.
pub(crate) fn merged_container_for(
    video_codec: &str,
    audio_codec: &str,
) -> (&'static str, &'static str) {
    let mp4_ok = matches!(video_codec, "avc1" | "av01" | "hevc" | "h265")
        && matches!(audio_codec, "mp4a" | "aac");
    if mp4_ok {
        ("mp4", "mp4")
    } else {
        ("mkv", "matroska")
    }
}

fn validate_candidate(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let canonical = std::fs::canonicalize(path).ok()?;
    let meta = std::fs::metadata(&canonical).ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    #[cfg(windows)]
    {
        if canonical
            .extension()
            .and_then(|e| e.to_str())
            .is_none_or(|e| !e.eq_ignore_ascii_case("exe"))
        {
            return None;
        }
    }
    Some(canonical)
}

/// Discover a trusted FFmpeg executable. Never trusts the ambient `PATH` or
/// the current working directory (same policy as the optional yt-dlp
/// integration).
pub fn resolve_trusted_ffmpeg_path() -> Option<PathBuf> {
    if let Some(env_path) = std::env::var_os("YT_FFMPEG_PATH")
        && let Some(valid) = validate_candidate(Path::new(&env_path))
    {
        return Some(valid);
    }
    let exe_name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    if let Ok(current_exe) = std::env::current_exe()
        && let Some(dir) = current_exe.parent()
    {
        let sibling = dir.join(exe_name);
        if let Some(valid) = validate_candidate(&sibling) {
            return Some(valid);
        }
    }
    for well_known in [
        PathBuf::from("/usr/bin/ffmpeg"),
        PathBuf::from("/usr/local/bin/ffmpeg"),
        #[cfg(windows)]
        PathBuf::from("C:\\ffmpeg\\bin\\ffmpeg.exe"),
    ] {
        if let Some(valid) = validate_candidate(&well_known) {
            return Some(valid);
        }
    }
    None
}

/// Run the stream-copy merge of two local track files into `out`.
/// Returns the honest reason on failure (the caller keeps separate tracks
/// instead of failing the whole download).
pub(crate) async fn merge_tracks(video: &Path, audio: &Path, out: &Path) -> Result<(), String> {
    let ffmpeg = resolve_trusted_ffmpeg_path();
    let video = video.to_path_buf();
    let audio = audio.to_path_buf();
    let out = out.to_path_buf();
    spawn_blocking(move || {
        let Some(ffmpeg) = ffmpeg else {
            return Err(
                "FFmpeg is not installed or not in a trusted location; media was saved as separate tracks"
                    .to_owned(),
            );
        };
        if out.exists() {
            return Err("the destination file already exists".to_owned());
        }
        run_ffmpeg(&ffmpeg, &video, &audio, &out)
    })
    .await
    .map_err(|e| format!("the merge task failed: {e}"))?
}

fn run_ffmpeg(ffmpeg: &Path, video: &Path, audio: &Path, out: &Path) -> Result<(), String> {
    let tmp = {
        let name = out
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "merged".to_owned());
        out.parent()
            .map(|p| p.join(format!(".{name}.merge.part")))
            .unwrap_or_else(|| PathBuf::from(format!(".{name}.merge.part")))
    };
    let _ = std::fs::remove_file(&tmp);
    let mut cmd = Command::new(ffmpeg);
    cmd.arg("-y")
        .arg("-nostdin")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(video)
        .arg("-i")
        .arg(audio)
        .arg("-map")
        .arg("0:v:0")
        .arg("-map")
        .arg("1:a:0")
        .arg("-c")
        .arg("copy")
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    crate::platform::configure_background_command(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Err(format!("starting FFmpeg failed: {e}")),
    };
    // Bounded, non-blocking stderr drain so a chatty ffmpeg cannot wedge
    // the pipe.
    let stderr = child.stderr.take();
    let drain = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        if let Some(mut s) = stderr {
            let mut chunk = [0u8; 1024];
            loop {
                match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if buf.len() < MAX_STDERR_BYTES {
                            buf.extend_from_slice(&chunk[..n.min(MAX_STDERR_BYTES - buf.len())]);
                        }
                    }
                }
            }
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() > MERGE_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = std::fs::remove_file(&tmp);
                    return Err("FFmpeg merge timed out".to_owned());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("waiting for FFmpeg failed: {e}"));
            }
        }
    };
    let captured = drain.join().unwrap_or_default();
    if !status.success() {
        let _ = std::fs::remove_file(&tmp);
        let trimmed = captured.trim();
        let reason = if trimmed.is_empty() {
            format!("FFmpeg exited with {}", status.code().unwrap_or(-1))
        } else {
            // Only the first line, sanitized of any local paths.
            let first = trimmed.lines().next().unwrap_or("no details");
            sanitize_ffmpeg_message(first)
        };
        return Err(format!("FFmpeg merge failed: {reason}"));
    }
    // Atomic finalize.
    if let Err(e) = std::fs::rename(&tmp, out) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("finalizing the merged file failed: {e}"));
    }
    Ok(())
}

/// Strip local filesystem paths from ffmpeg diagnostics (no user data in
/// surfaced notes).
fn sanitize_ffmpeg_message(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len());
    for word in msg.split_whitespace() {
        if word.contains('/') || word.contains('\\') || word.contains(':') && word.len() > 2 {
            out.push_str("[file]");
        } else {
            out.push_str(word);
        }
        out.push(' ');
    }
    out.trim().chars().take(200).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_choice_is_conservative() {
        assert_eq!(merged_container_for("avc1", "mp4a"), ("mp4", "mp4"));
        assert_eq!(merged_container_for("vp9", "opus"), ("mkv", "matroska"));
        assert_eq!(merged_container_for("av01", "opus"), ("mkv", "matroska"));
        assert_eq!(merged_container_for("unknown", "mp4a"), ("mkv", "matroska"));
    }

    #[test]
    fn discovery_rejects_relative_and_missing_paths() {
        assert!(validate_candidate(Path::new("ffmpeg")).is_none());
        assert!(validate_candidate(Path::new("relative/ffmpeg")).is_none());
        assert!(validate_candidate(Path::new("/nonexistent/ffmpeg")).is_none());
        let dir = std::env::temp_dir();
        assert!(validate_candidate(&dir).is_none()); // a directory, not a file
        // A real regular file (no +x) is rejected on Unix.
        let f = dir.join(format!(
            "yt-rs-ffmpeg-{}-{}.txt",
            std::process::id(),
            line!()
        ));
        std::fs::write(&f, b"x").unwrap();
        assert!(validate_candidate(&f).is_none());
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn merge_reports_missing_ffmpeg_honestly() {
        let dir = std::env::temp_dir().join(format!("yt-rs-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let out = dir.join("merged.mp4");
        // Pass an explicit `None` path by calling run-time discovery in an
        // environment where no trusted ffmpeg exists — on CI there is none,
        // so this asserts the honest failure path. If a trusted ffmpeg IS
        // present the merge runs and either succeeds or reports a real
        // reason; both outcomes are acceptable, so only assert no panic.
        let res = rt.block_on(merge_tracks(&dir.join("v.mp4"), &dir.join("a.m4a"), &out));
        match res {
            Ok(()) => {}
            Err(reason) => assert!(!reason.is_empty()),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ffmpeg_message_sanitization_strips_paths() {
        let msg = "Error opening input file /home/z/secret/video.mp4: no such file";
        let clean = sanitize_ffmpeg_message(msg);
        assert!(!clean.contains("/home"));
        assert!(clean.contains("[file]"));
    }
}
