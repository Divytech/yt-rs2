pub mod autostart;
pub mod cli;
pub mod deeplink;
pub mod discord;
pub mod events;
pub mod instance;
pub mod power;
pub mod win_shell;
pub mod window;

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static ATOMIC_SEQ: AtomicU64 = AtomicU64::new(1);

/// Returns the per-secret size limit for the active OS credential store.
pub fn keyring_chunk_size() -> usize {
    // Windows Credential Manager caps each secret at 2,560 bytes.
    if cfg!(windows) { 2560 } else { usize::MAX }
}

/// Returns an explicit portable root `<exe_dir>/yt-rs-data` ONLY when `YT_DATA_DIR` is set or
/// an explicit `portable.txt` marker sits beside a writable executable directory.
pub fn explicit_portable_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("YT_DATA_DIR") {
        let p = PathBuf::from(dir);
        if !p.as_os_str().is_empty() {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let parent = exe.parent()?;
    if !parent.join("portable.txt").is_file() {
        return None;
    }
    let root = parent.join("yt-rs-data");
    let _ = create_private_dir(&root);
    let probe = root.join(format!(".write-probe-{}", std::process::id()));
    if OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_ok()
    {
        let _ = std::fs::remove_file(&probe);
        Some(root)
    } else {
        None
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

/// Registers user-scoped OS app identity (Windows AUMID + DisplayName) before window creation.
pub fn init_app_identity() {
    win_shell::init_app_identity();
}

/// Encodes a Rust string as a NUL-terminated UTF-16 buffer for Win32 wide APIs.
#[cfg(windows)]
pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
