use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{AppError, sanitize_log_text};
use crate::platform;
use crate::platform::version::BuildInfo;

const MAX_LOG_BYTES: u64 = 1024 * 1024;
const MAX_ROTATED_LOGS: usize = 3;
const MAX_LOG_LINE_LEN: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Error,
    Warn,
    Info,
}

impl LogLevel {
    fn tag(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
        }
    }
}

struct LogSink {
    dir: PathBuf,
    path: PathBuf,
    file: Option<File>,
    written: u64,
}

impl LogSink {
    fn open(dir: PathBuf) -> Self {
        let _ = platform::create_private_dir(&dir);
        let path = dir.join("yt-rs.log");
        let existing_len = fs::metadata(&path).map_or(0, |m| m.len());
        let mut sink = Self {
            dir,
            path,
            file: None,
            written: existing_len,
        };
        if sink.written >= MAX_LOG_BYTES {
            sink.rotate();
        } else {
            sink.file = open_append(&sink.path);
        }
        sink
    }

    fn rotate(&mut self) {
        self.file = None;
        for idx in (1..=MAX_ROTATED_LOGS).rev() {
            let src = if idx == 1 {
                self.path.clone()
            } else {
                self.dir.join(format!("yt-rs.log.{}", idx - 1))
            };
            let dst = self.dir.join(format!("yt-rs.log.{idx}"));
            if src.exists() {
                let _ = fs::remove_file(&dst);
                let _ = fs::rename(&src, &dst);
            }
        }
        self.written = 0;
        self.file = open_append(&self.path);
    }

    fn write_entry(&mut self, level: LogLevel, msg: &str) {
        let clean = sanitize_log_text(msg, MAX_LOG_LINE_LEN);
        if clean.is_empty() {
            return;
        }
        let ts = now_unix();
        let line = format!("[{ts}] [{}] {clean}\n", level.tag());
        if self.written.saturating_add(line.len() as u64) > MAX_LOG_BYTES {
            self.rotate();
        }
        if self.file.is_none() {
            self.file = open_append(&self.path);
        }
        if let Some(f) = &mut self.file
            && f.write_all(line.as_bytes()).is_ok()
        {
            self.written = self.written.saturating_add(line.len() as u64);
        }
    }
}

fn open_append(path: &Path) -> Option<File> {
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path).ok()
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

static LOGGER: OnceLock<Mutex<LogSink>> = OnceLock::new();
static SESSION_ID: OnceLock<String> = OnceLock::new();

pub fn crash_session_id() -> &'static str {
    SESSION_ID
        .get_or_init(|| format!("yt-{}-{}", now_unix(), std::process::id()))
        .as_str()
}

/// Initializes the bounded, rotating, secret-sanitized file logger in `logs_dir`.
pub fn init_logging(logs_dir: &Path, safe_mode: bool) {
    let sink = LOGGER.get_or_init(|| Mutex::new(LogSink::open(logs_dir.to_path_buf())));
    let info = BuildInfo::current();
    let sid = crash_session_id();
    if let Ok(mut guard) = sink.lock() {
        guard.write_entry(
            LogLevel::Info,
            &format!(
                "session={sid} start {} safe_mode={safe_mode}",
                info.version_line()
            ),
        );
    }
}

pub fn log_info(msg: &str) {
    if let Some(sink) = LOGGER.get()
        && let Ok(mut guard) = sink.lock()
    {
        guard.write_entry(LogLevel::Info, msg);
    }
}

pub fn log_warn(msg: &str) {
    if let Some(sink) = LOGGER.get()
        && let Ok(mut guard) = sink.lock()
    {
        guard.write_entry(LogLevel::Warn, msg);
    }
}

pub fn log_error(msg: &str) {
    if let Some(sink) = LOGGER.get()
        && let Ok(mut guard) = sink.lock()
    {
        guard.write_entry(LogLevel::Error, msg);
    }
}

/// Installs a sanitized panic hook that writes a local crash report (never auto-uploaded,
/// never containing cookies, signed URLs, or private session history).
pub fn install_panic_hook(logs_dir: PathBuf, safe_mode: bool) {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic_info| {
        let payload = if let Some(s) = panic_info.payload().downcast_ref::<&str>() {
            (*s).to_owned()
        } else if let Some(s) = panic_info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_owned()
        };
        let location = panic_info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_owned());
        let report = format_crash_report(&payload, &location, safe_mode);
        let _ = write_crash_report(&logs_dir, &report);
        log_error(&format!(
            "PANIC at {location}: {}",
            sanitize_log_text(&payload, 240)
        ));
        default_hook(panic_info);
    }));
}

pub fn format_crash_report(payload: &str, location: &str, safe_mode: bool) -> String {
    let info = BuildInfo::current();
    let sid = crash_session_id();
    let clean_payload = sanitize_log_text(payload, 400);
    let clean_loc = sanitize_log_text(location, 200);
    format!(
        "yt-rs Crash Diagnostic Report (local-only, sanitized)\n\
         session_id: {sid}\n\
         timestamp_unix: {}\n\
         version: {}\n\
         os_arch: {}/{}\n\
         safe_mode: {safe_mode}\n\
         location: {clean_loc}\n\
         message: {clean_payload}\n",
        now_unix(),
        info.version_line(),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

fn write_crash_report(logs_dir: &Path, report: &str) -> std::io::Result<PathBuf> {
    platform::create_private_dir(logs_dir)?;
    let path = logs_dir.join(format!("crash-{}.txt", crash_session_id()));
    platform::write_atomic(&path, report.as_bytes())?;
    Ok(path)
}

pub fn recent_log_tail(logs_dir: &Path, max_lines: usize) -> Vec<String> {
    let Ok(bytes) = fs::read(logs_dir.join("yt-rs.log")) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..]
        .iter()
        .map(|l| sanitize_log_text(l, MAX_LOG_LINE_LEN))
        .collect()
}

pub struct DiagnosticBundleInput<'a> {
    pub logs_dir: &'a Path,
    pub exports_dir: &'a Path,
    pub storage_mode: &'a str,
    pub safe_mode: bool,
    pub hwdec_enabled: bool,
    pub hwdec_active: &'a str,
    pub video_codec: &'a str,
    pub audio_device: &'a str,
    pub buffer_profile: &'a str,
    pub power_mode: &'a str,
    pub private_mode: bool,
}

/// Exports a user-initiated, secret-free diagnostic bundle to `exports_dir`.
/// Contains zero cookies, tokens, signed playback URLs, or watch/search history.
pub fn export_diagnostic_bundle(input: &DiagnosticBundleInput<'_>) -> Result<PathBuf, AppError> {
    let info = BuildInfo::current();
    let ts = now_unix();
    let mut body = String::with_capacity(4096);
    body.push_str("yt-rs Sanitized Diagnostic Bundle\n");
    body.push_str("Note: Contains zero cookies, auth tokens, signed URLs, or viewing history.\n\n");
    body.push_str(&format!("application: {}\n", info.version_line()));
    body.push_str(&format!("aumid: {}\n", info.aumid));
    body.push_str(&format!("schema_version: v{}\n", info.schema_version));
    body.push_str(&format!("session_id: {}\n", crash_session_id()));
    body.push_str(&format!(
        "os_arch: {}/{}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    body.push_str(&format!("storage_mode: {}\n", input.storage_mode));
    body.push_str(&format!("safe_mode: {}\n", input.safe_mode));
    body.push_str(&format!("private_session: {}\n", input.private_mode));
    body.push_str(&format!(
        "decoder: hwdec_enabled={} hwdec_active={} codec={}\n",
        input.hwdec_enabled,
        sanitize_log_text(input.hwdec_active, 64),
        sanitize_log_text(input.video_codec, 64)
    ));
    body.push_str(&format!(
        "audio_device: {}\n",
        sanitize_log_text(input.audio_device, 128)
    ));
    body.push_str(&format!(
        "profiles: buffer={} power={}\n",
        input.buffer_profile, input.power_mode
    ));

    let libmpv_found = platform::mpv_search_dirs().iter().any(|d| {
        platform::mpv_library_names()
            .iter()
            .any(|n| d.join(n).is_file())
    });
    body.push_str(&format!("bundled_libmpv_present: {libmpv_found}\n"));

    let tail = recent_log_tail(input.logs_dir, 80);
    body.push_str(&format!(
        "\n--- Recent Sanitized Logs ({} lines) ---\n",
        tail.len()
    ));
    for line in tail {
        body.push_str(&line);
        body.push('\n');
    }

    if let Some(latest_crash) = latest_crash_summary(input.logs_dir) {
        body.push_str("\n--- Latest Local Crash Report ---\n");
        body.push_str(&latest_crash);
        body.push('\n');
    }

    platform::create_private_dir(input.exports_dir)
        .map_err(|e| AppError::Storage(format!("create exports dir: {e}")))?;
    let out_path = input
        .exports_dir
        .join(format!("yt-rs-diagnostics-{ts}.txt"));
    platform::write_atomic(&out_path, body.as_bytes())
        .map_err(|e| AppError::Storage(format!("export diagnostics: {e}")))?;
    Ok(out_path)
}

fn latest_crash_summary(logs_dir: &Path) -> Option<String> {
    let mut crashes: Vec<PathBuf> = fs::read_dir(logs_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("crash-") && n.ends_with(".txt"))
        })
        .collect();
    crashes.sort();
    let newest = crashes.pop()?;
    let bytes = fs::read(&newest).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let sanitized: Vec<String> = text
        .lines()
        .take(24)
        .map(|l| sanitize_log_text(l, MAX_LOG_LINE_LEN))
        .collect();
    Some(sanitized.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_bounded_logs_and_redacts_secrets_in_crash_and_diagnostic_bundle() {
        let root = std::env::temp_dir().join(format!("yt-rs-log-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let logs = root.join("logs");
        let exports = root.join("exports");

        let mut sink = LogSink::open(logs.clone());
        sink.write_entry(
            LogLevel::Warn,
            "failed request https://rr1.googlevideo.com/videoplayback?sig=LEAKME Cookie: SAPISID=COOKIE_SECRET",
        );
        // Trigger rotation cleanly.
        sink.written = MAX_LOG_BYTES;
        sink.write_entry(LogLevel::Info, "rotated ok");
        drop(sink);

        assert!(logs.join("yt-rs.log.1").is_file());
        let rotated = fs::read_to_string(logs.join("yt-rs.log.1")).unwrap();
        assert!(!rotated.contains("LEAKME"));
        assert!(!rotated.contains("COOKIE_SECRET"));
        assert!(rotated.contains("[redacted-url]"));

        let crash = format_crash_report(
            "panic on https://youtube.com/watch?v=1&sig=SECRET Authorization: SAPISIDHASH xyz",
            "src/app/state.rs:10:1",
            true,
        );
        assert!(!crash.contains("SECRET"));
        assert!(!crash.contains("SAPISIDHASH xyz"));
        write_crash_report(&logs, &crash).unwrap();

        let bundle = export_diagnostic_bundle(&DiagnosticBundleInput {
            logs_dir: &logs,
            exports_dir: &exports,
            storage_mode: "portable",
            safe_mode: true,
            hwdec_enabled: false,
            hwdec_active: "no",
            video_codec: "none",
            audio_device: "auto",
            buffer_profile: "Balanced",
            power_mode: "Balanced",
            private_mode: true,
        })
        .unwrap();
        let content = fs::read_to_string(&bundle).unwrap();
        assert!(content.contains("safe_mode: true"));
        assert!(content.contains("storage_mode: portable"));
        assert!(!content.contains("LEAKME"));
        assert!(!content.contains("COOKIE_SECRET"));
        assert!(!content.contains("SECRET"));

        let _ = fs::remove_dir_all(&root);
    }
}
