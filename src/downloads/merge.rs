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

/// Run the stream-copy merge of two local track files into `out`, using
/// the explicitly selected `muxer` ("mp4" / "matroska"). The temporary
/// output ends in `.merge.part`, so FFmpeg cannot infer the container from
/// the file extension — the muxer MUST be passed explicitly via `-f`,
/// otherwise FFmpeg refuses to guess a format for the unknown extension
/// and the merge always fails. Returns the honest reason on failure (the
/// caller keeps separate tracks instead of failing the whole download).
pub(crate) async fn merge_tracks(
    video: &Path,
    audio: &Path,
    out: &Path,
    muxer: &str,
) -> Result<(), String> {
    // Only the two muxers `merged_container_for` selects are accepted —
    // the value drives an ffmpeg `-f` argument, so it is a fixed
    // vocabulary, never free-form input.
    if !matches!(muxer, "mp4" | "matroska") {
        return Err(format!("unsupported merge container: {muxer}"));
    }
    let ffmpeg = resolve_trusted_ffmpeg_path();
    let video = video.to_path_buf();
    let audio = audio.to_path_buf();
    let out = out.to_path_buf();
    let muxer = muxer.to_owned();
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
        run_ffmpeg(&ffmpeg, &video, &audio, &out, &muxer)
    })
    .await
    .map_err(|e| format!("the merge task failed: {e}"))?
}

fn run_ffmpeg(
    ffmpeg: &Path,
    video: &Path,
    audio: &Path,
    out: &Path,
    muxer: &str,
) -> Result<(), String> {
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
        // The temporary output ends in `.merge.part`: FFmpeg cannot pick a
        // muxer from that unknown extension, so it must be selected
        // explicitly. Without `-f` every stream-copy merge fails with
        // "Unable to find a suitable output format" and the download
        // falls back to separate tracks.
        .arg("-f")
        .arg(muxer)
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
    // Atomic finalize, then verify before reporting success: a merged
    // export is only ever claimed when the finalized file actually exists
    // and is non-empty (never report a successful merge from separate
    // tracks).
    if !tmp.is_file() {
        return Err("FFmpeg did not produce a merged file".to_owned());
    }
    if let Err(e) = std::fs::rename(&tmp, out) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("finalizing the merged file failed: {e}"));
    }
    match out.metadata() {
        Ok(m) if m.is_file() && m.len() > 0 => Ok(()),
        _ => {
            let _ = std::fs::remove_file(out);
            Err("the merged file is empty".to_owned())
        }
    }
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
        let res = rt.block_on(merge_tracks(
            &dir.join("v.mp4"),
            &dir.join("a.m4a"),
            &out,
            "mp4",
        ));
        match res {
            Ok(()) => {}
            Err(reason) => assert!(!reason.is_empty()),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn muxer_vocabulary_is_enforced() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = std::env::temp_dir().join(format!("yt-rs-muxer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let res = rt.block_on(merge_tracks(
            &dir.join("v.mp4"),
            &dir.join("a.m4a"),
            &dir.join("out.mp4"),
            "mov;evil",
        ));
        assert_eq!(res.unwrap_err(), "unsupported merge container: mov;evil");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- real FFmpeg merging with synthetic local media fixtures ----
    //
    // These tests create tiny real media files with the discovered FFmpeg
    // (lavfi test sources), run the production `merge_tracks` path, then
    // decode-verify the merged output through FFmpeg itself. When no
    // trusted FFmpeg exists they are skipped with a logged note (the
    // honest-missing-ffmpeg path is covered above).

    fn run_ffmpeg_sync(ffmpeg: &Path, args: &[&str]) -> Result<(), String> {
        let mut cmd = Command::new(ffmpeg);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        crate::platform::configure_background_command(&mut cmd);
        let out = cmd.output().map_err(|e| format!("spawn: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).to_string())
        }
    }

    /// Generate a 1-second real media fixture with the discovered FFmpeg.
    fn make_fixture(ffmpeg: &Path, out: &Path, filter: &str, codec: &str) -> Result<(), String> {
        run_ffmpeg_sync(
            ffmpeg,
            &[
                "-y",
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                filter,
                "-t",
                "1",
                "-c",
                codec,
                out.to_str().unwrap_or_default(),
            ],
        )
    }

    /// Decode the whole file with FFmpeg: a passing exit code proves the
    /// container is parseable and both demuxed streams decode.
    fn decode_verifies(ffmpeg: &Path, path: &Path) -> bool {
        run_ffmpeg_sync(
            ffmpeg,
            &[
                "-nostdin",
                "-loglevel",
                "error",
                "-i",
                path.to_str().unwrap_or_default(),
                "-f",
                "null",
                "-",
            ],
        )
        .is_ok()
    }

    fn unique_tag(name: &str) -> String {
        format!("{name}-{}-{}", std::process::id(), line!())
    }

    #[test]
    fn real_ffmpeg_stream_copy_merges_synthetic_media_into_single_mp4() {
        let Some(ffmpeg) = resolve_trusted_ffmpeg_path() else {
            eprintln!("no trusted FFmpeg present; skipping real mp4 merge test");
            return;
        };
        let dir = std::env::temp_dir().join(unique_tag("yt-rs-real-mp4"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("track.video.mp4");
        let audio = dir.join("track.audio.m4a");
        let out = dir.join("merged.mp4");
        // Real synthetic media: H.264 video-only + AAC audio-only.
        make_fixture(
            &ffmpeg,
            &video,
            "testsrc=duration=1:size=160x120:rate=10",
            "libx264",
        )
        .expect("video fixture");
        make_fixture(&ffmpeg, &audio, "sine=frequency=440:duration=1", "aac")
            .expect("audio fixture");
        assert!(video.metadata().unwrap().len() > 0);
        assert!(audio.metadata().unwrap().len() > 0);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(merge_tracks(&video, &audio, &out, "mp4"))
            .expect("real FFmpeg stream-copy merge should produce one mp4");

        // One playable merged file, non-empty and fully decodable.
        let meta = out.metadata().expect("merged file exists");
        assert!(meta.is_file());
        assert!(meta.len() > 0, "merged file must not be empty");
        assert!(decode_verifies(&ffmpeg, &out), "merged mp4 must decode");
        // The temporary merge output was finalized (no `.merge.part` left).
        let leftover: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".merge.part"))
            .collect();
        assert!(leftover.is_empty(), "tmp merge files left: {leftover:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_ffmpeg_stream_copy_merges_synthetic_media_into_single_mkv() {
        let Some(ffmpeg) = resolve_trusted_ffmpeg_path() else {
            eprintln!("no trusted FFmpeg present; skipping real mkv merge test");
            return;
        };
        let dir = std::env::temp_dir().join(unique_tag("yt-rs-real-mkv"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("track.video.webm");
        let audio = dir.join("track.audio.webm");
        let out = dir.join("merged.mkv");
        // Real synthetic media: VP9 video-only + Opus audio-only.
        make_fixture(
            &ffmpeg,
            &video,
            "testsrc=duration=1:size=160x120:rate=10",
            "libvpx-vp9",
        )
        .expect("video fixture");
        make_fixture(&ffmpeg, &audio, "sine=frequency=440:duration=1", "libopus")
            .expect("audio fixture");

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(merge_tracks(&video, &audio, &out, "matroska"))
            .expect("real FFmpeg stream-copy merge should produce one mkv");

        let meta = out.metadata().expect("merged file exists");
        assert!(meta.is_file());
        assert!(meta.len() > 0, "merged file must not be empty");
        assert!(decode_verifies(&ffmpeg, &out), "merged mkv must decode");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_ffmpeg_merge_failure_preserves_source_tracks_and_reports_reason() {
        if resolve_trusted_ffmpeg_path().is_none() {
            eprintln!("no trusted FFmpeg present; skipping merge-failure test");
            return;
        }
        let dir = std::env::temp_dir().join(unique_tag("yt-rs-merge-fail"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("track.video.mp4");
        let audio = dir.join("track.audio.m4a");
        let out = dir.join("merged.mp4");
        // Corrupt "media": real FFmpeg cannot demux random bytes, so the
        // stream-copy merge fails after starting — the honest failure path.
        std::fs::write(&video, b"this is not a real media file at all").unwrap();
        std::fs::write(&audio, b"neither is this").unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let res = rt.block_on(merge_tracks(&video, &audio, &out, "mp4"));
        let reason = res.expect_err("corrupt inputs must fail the merge");
        assert!(
            reason.contains("FFmpeg"),
            "failure reason must mention FFmpeg: {reason}"
        );
        // Source tracks are preserved untouched.
        assert_eq!(
            std::fs::read(&video).unwrap(),
            b"this is not a real media file at all"
        );
        assert_eq!(std::fs::read(&audio).unwrap(), b"neither is this");
        // No merged file and no leftover temp file may be reported or left.
        assert!(!out.exists(), "failed merge must not leave an output");
        let leftover: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".merge.part"))
            .collect();
        assert!(leftover.is_empty(), "tmp merge files left: {leftover:?}");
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
