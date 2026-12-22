pub mod autostart;
pub mod cli;
pub mod deeplink;
pub mod discord;
pub mod events;
pub mod instance;
pub mod logging;
pub mod power;
pub mod updater;
pub mod version;
pub mod win_shell;
pub mod window;

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

static ATOMIC_SEQ: AtomicU64 = AtomicU64::new(1);
static PORTABLE_CLI_OVERRIDE: OnceLock<PortableRequest> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortableRequest {
    ExeSibling,
    CustomDir(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortableStatus {
    Standard,
    Active(PathBuf),
    ReadOnlyFallback { attempted: PathBuf },
}

impl PortableStatus {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Standard => "Standard (per-user)",
            Self::Active(_) => "Portable (local data directory)",
            Self::ReadOnlyFallback { .. } => "Standard fallback (portable path read-only)",
        }
    }
}

/// Configures an explicit portable-data request parsed from CLI (`--portable` / `--portable-dir`).
pub fn set_portable_request(req: PortableRequest) {
    let _ = PORTABLE_CLI_OVERRIDE.set(req);
}

/// Returns the per-secret size limit for the active OS credential store.
pub fn keyring_chunk_size() -> usize {
    // Windows Credential Manager caps each secret at 2,560 bytes.
    if cfg!(windows) { 2560 } else { usize::MAX }
}

fn test_writable_dir(root: &Path) -> bool {
    if create_private_dir(root).is_err() {
        return false;
    }
    let seq = ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed);
    let probe = root.join(format!(".write-probe-{}-{seq}", std::process::id()));
    if OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok()
    {
        let _ = std::fs::remove_file(&probe);
        true
    } else {
        false
    }
}

/// Resolves whether portable-data mode is active, standard per-user mode is active, or a
/// requested portable path was read-only and fell back safely to per-user storage.
pub fn portable_status() -> PortableStatus {
    if let Some(dir) = std::env::var_os("YT_DATA_DIR") {
        let p = PathBuf::from(dir);
        if !p.as_os_str().is_empty() {
            return if test_writable_dir(&p) {
                PortableStatus::Active(p)
            } else {
                PortableStatus::ReadOnlyFallback { attempted: p }
            };
        }
    }
    if let Some(req) = PORTABLE_CLI_OVERRIDE.get() {
        let target = match req {
            PortableRequest::CustomDir(p) => p.clone(),
            PortableRequest::ExeSibling => std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(|p| p.join("yt-rs-data")))
                .unwrap_or_else(|| PathBuf::from("yt-rs-data")),
        };
        return if test_writable_dir(&target) {
            PortableStatus::Active(target)
        } else {
            PortableStatus::ReadOnlyFallback { attempted: target }
        };
    }
    let Some(exe) = std::env::current_exe().ok() else {
        return PortableStatus::Standard;
    };
    let Some(parent) = exe.parent() else {
        return PortableStatus::Standard;
    };
    if !parent.join("portable.txt").is_file() {
        return PortableStatus::Standard;
    }
    let root = parent.join("yt-rs-data");
    if test_writable_dir(&root) {
        PortableStatus::Active(root)
    } else {
        PortableStatus::ReadOnlyFallback { attempted: root }
    }
}

/// Returns an explicit writable portable root ONLY when `YT_DATA_DIR`, `--portable`,
/// `--portable-dir`, or a `portable.txt` marker beside a writable executable directory is active.
pub fn explicit_portable_root() -> Option<PathBuf> {
    match portable_status() {
        PortableStatus::Active(root) => Some(root),
        PortableStatus::Standard | PortableStatus::ReadOnlyFallback { .. } => None,
    }
}

/// Returns the user-local application data directory for databases, profiles, and temp state.
pub fn data_dir() -> PathBuf {
    if let Some(root) = explicit_portable_root() {
        return root.join("data");
    }
    directories::ProjectDirs::from("", "", "yt-rs")
        .map(|d| d.data_local_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join("yt-rs").join("data"))
}

/// Returns the platform user configuration directory.
pub fn config_dir() -> PathBuf {
    if let Some(root) = explicit_portable_root() {
        return root.join("config");
    }
    directories::ProjectDirs::from("", "", "yt-rs")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join("yt-rs").join("config"))
}

/// Returns the platform disposable cache directory.
pub fn cache_dir() -> PathBuf {
    if let Some(root) = explicit_portable_root() {
        return root.join("cache");
    }
    directories::ProjectDirs::from("", "", "yt-rs")
        .map(|d| d.cache_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join("yt-rs").join("cache"))
}

/// Atomically writes `bytes` to `target` via sibling exclusive temp file (`0o600` on Unix),
/// `sync_all`, and rename. Cleans up temp files on error.
pub fn write_atomic(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    create_private_dir(parent)?;
    let seq = ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("data");
    let tmp = parent.join(format!(".{name}.tmp-{}-{seq}", std::process::id()));
    let write_res = (|| -> io::Result<()> {
        let mut f = create_private_file_excl(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, target)
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res
}

/// Returns the user-local directory for captured playback screenshots.
pub fn screenshots_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|u| u.picture_dir().map(|p| p.join("yt-rs")))
        .unwrap_or_else(|| data_dir().join("screenshots"))
}

/// Creates a private directory (`0o700` on Unix) under user-scoped app data.
pub fn create_private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

/// Atomically creates a brand-new secret file (`O_EXCL` + `0o600` on Unix) rejecting pre-existing
/// files or symlinks.
pub fn create_private_file_excl(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

pub fn restrict_file_permissions(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

/// Removes a temporary directory, retrying briefly while child processes release file locks.
pub fn cleanup_dir(dir: &Path) {
    for _ in 0..8 {
        if std::fs::remove_dir_all(dir).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

/// Configures background subprocesses cleanly (hiding console flashes on Windows).
pub fn configure_background_command(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Platform dynamic-library candidates for `libmpv`.
pub fn mpv_library_names() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &["libmpv-2.dll", "mpv-2.dll"]
    }
    #[cfg(target_os = "macos")]
    {
        &["libmpv.2.dylib", "libmpv.dylib"]
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        &["libmpv.so.2", "libmpv.so"]
    }
}

/// Ordered directories searched for a bundled `libmpv`. Never includes untrusted working directories.
pub fn mpv_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        dirs.push(parent.to_path_buf());
    }
    // Only search the cargo workspace directory in debug/test builds; release builds load
    // strictly from the application executable directory (and standard OS paths on Unix).
    if cfg!(any(debug_assertions, test)) {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if !dirs.contains(&manifest_dir) {
            dirs.push(manifest_dir);
        }
    }
    dirs
}

/// Validates navigation targets inside the interactive login WebView, allowing only HTTPS origins
/// (plus initial `about:blank`). Blocks `http://`, `file://`, `javascript:`, and `data:`.
pub fn is_safe_login_navigation(url: &str) -> bool {
    url == "about:blank" || url.starts_with("https://")
}

/// Applies platform-specific WebView flags required so exported Google cookies remain portable,
/// while preserving browser security protections (SmartScreen stays enabled).
pub fn configure_login_webview<'a>(builder: wry::WebViewBuilder<'a>) -> wry::WebViewBuilder<'a> {
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        // Keep Edge SmartScreen enabled; disable only device-bound cookie tying so Google OAuth
        // session cookies can authenticate API calls outside Edge.
        builder.with_additional_browser_args(
            "--disable-features=DeviceBoundSessions,EnableBoundSessionCredentials",
        )
    };
    #[cfg(target_os = "macos")]
    let builder = {
        use wry::WebViewBuilderExtDarwin;
        builder.with_user_agent(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
        )
    };
    #[cfg(not(debug_assertions))]
    let builder = builder.with_devtools(false);
    builder
        .with_navigation_handler(|url| is_safe_login_navigation(&url))
        .with_new_window_req_handler(|url, _| {
            if is_safe_login_navigation(&url) {
                wry::NewWindowResponse::Allow
            } else {
                wry::NewWindowResponse::Deny
            }
        })
}

/// Builds the OS-native WebView inside `window`.
pub fn build_login_webview<'a>(
    builder: wry::WebViewBuilder<'a>,
    window: &tao::window::Window,
) -> Result<wry::WebView, String> {
    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let _ = ();
        builder
            .build_gtk(window.default_vbox().expect("tao vbox"))
            .map_err(|e| format!("webview build: {e}"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        builder
            .build(window)
            .map_err(|e| format!("webview build: {e}"))
    }
}

/// Fetches valid non-control YouTube auth cookies from the login WebView.
pub fn read_youtube_cookies(
    webview: &wry::WebView,
    youtube_home: &str,
) -> Result<Vec<String>, String> {
    #[cfg(target_os = "macos")]
    let cookies_res = webview.cookies().map(|all| {
        all.into_iter()
            .filter(|c| {
                c.domain().is_some_and(|d| {
                    d.trim_start_matches('.')
                        .eq_ignore_ascii_case("youtube.com")
                        || d.to_ascii_lowercase().ends_with(".youtube.com")
                })
            })
            .collect::<Vec<_>>()
    });
    #[cfg(not(target_os = "macos"))]
    let cookies_res = webview.cookies_for_url(youtube_home);

    let cookies = cookies_res.map_err(|e| format!("read cookies: {e}"))?;
    let has_sapisid = cookies.iter().any(|c| {
        matches!(c.name(), "SAPISID" | "__Secure-1PAPISID") && !c.value().trim().is_empty()
    });
    if !has_sapisid {
        return Ok(Vec::new());
    }
    Ok(cookies
        .iter()
        .filter(|c| {
            let n = c.name();
            let v = c.value();
            !n.is_empty()
                && !n.chars().any(char::is_control)
                && !v.chars().any(char::is_control)
                && !n.contains(';')
                && !v.contains(';')
        })
        .map(|c| format!("{}={}", c.name(), c.value()))
        .collect())
}

/// Reads plain UTF-8 text from the OS clipboard strictly on explicit user action (never polled).
pub fn read_clipboard_text() -> Option<String> {
    #[cfg(windows)]
    {
        win_shell::read_clipboard_text()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Validates that a URL uses an `http://` or `https://` scheme with no control characters
/// or whitespace before passing it to an OS browser launcher.
pub(crate) fn is_http_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && url.bytes().all(|b| b > 0x20 && b != 0x7f)
}

/// Writes plain UTF-8 text to the OS clipboard strictly on explicit user action.
pub fn write_clipboard_text(text: &str) -> bool {
    #[cfg(windows)]
    {
        win_shell::write_clipboard_text(text)
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        false
    }
}

/// Opens a validated `http://` or `https://` URL in the user's default OS browser.
pub fn open_url_in_browser(url: &str) -> bool {
    if !is_http_url(url) {
        return false;
    }
    #[cfg(windows)]
    {
        win_shell::open_url_in_browser(url)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Registers user-scoped OS app identity (Windows AUMID + DisplayName) before window creation.
pub fn init_app_identity() {
    win_shell::init_app_identity();
}

/// Encodes a Rust string as a NUL-terminated UTF-16 buffer for Win32 wide APIs.
#[cfg(windows)]
pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Loads a Windows system DLL strictly from `%SystemRoot%\System32` (never searching the
/// executable directory or current working directory) to prevent DLL search-order hijacking.
#[cfg(windows)]
pub(crate) fn load_system32_library(dll_name: &str) -> Result<libloading::Library, String> {
    if dll_name.is_empty()
        || dll_name.contains('\\')
        || dll_name.contains('/')
        || dll_name.contains("..")
    {
        return Err("invalid system DLL name".into());
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemDirectoryW(buf: *mut u16, size: u32) -> u32;
    }
    let mut buf = [0u16; 260];
    // SAFETY: Valid writable UTF-16 buffer and length passed to `GetSystemDirectoryW`.
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return Err("could not resolve Windows System32 directory".into());
    }
    let sys_dir = String::from_utf16_lossy(&buf[..len]);
    let full = PathBuf::from(sys_dir).join(dll_name);
    // SAFETY: `full` is a canonical absolute path strictly inside `%SystemRoot%\System32`.
    unsafe { libloading::Library::new(&full) }.map_err(|e| format!("load {dll_name}: {e}"))
}

#[cfg(test)]
mod url_tests {
    use super::*;

    #[test]
    fn http_url_validation_rejects_unsafe_schemes_and_whitespace() {
        assert!(is_http_url("https://www.youtube.com/watch?v=5C_HPTJg5ek"));
        assert!(is_http_url(
            "https://www.youtube.com/watch?v=5C_HPTJg5ek&t=42s"
        ));
        assert!(is_http_url("http://example.com"));
        assert!(!is_http_url("javascript:alert(1)"));
        assert!(!is_http_url("file:///C:/Windows/notepad.exe"));
        assert!(!is_http_url("https://example.com/a b"));
        assert!(!is_http_url("https://example.com/\n"));
        assert!(!is_http_url(""));
        assert!(!open_url_in_browser("file:///C:/Windows/notepad.exe"));
        assert!(!open_url_in_browser("javascript:alert(1)"));
    }
}
