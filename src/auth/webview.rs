use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::platform;

use super::Session;

pub const LOGIN_FLAG: &str = "--login";
const LOGIN_START: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F";
const YOUTUBE_HOME: &str = "https://www.youtube.com/";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_IPC_BYTES: u64 = 128 * 1024;
static PROFILE_SEQ: AtomicU64 = AtomicU64::new(1);

fn cleanup_stale_login_profiles(base: &Path) {
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with("login-profile-") {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn make_nonce() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = PROFILE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{:x}-{}-{seq}", nanos, std::process::id())
}

fn read_bounded_stdout(mut reader: impl Read) -> String {
    let mut buf = Vec::new();
    let _ = (&mut reader).take(MAX_IPC_BYTES).read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).into_owned()
}

fn is_youtube_home_finish(url: &str) -> bool {
    url == "https://www.youtube.com"
        || url.starts_with(YOUTUBE_HOME)
        || url.starts_with("https://www.youtube.com?")
}

fn parse_login_ipc(stdout: &str, expected_nonce: &str) -> Result<Session, String> {
    let line = stdout.lines().last().unwrap_or_default().trim();
    if let Some(rest) = line.strip_prefix("cookie ") {
        let Some((nonce, cookie)) = rest.split_once(' ') else {
            return Err("invalid sign-in IPC response".to_owned());
        };
        if nonce != expected_nonce {
            return Err("sign-in IPC nonce mismatch".to_owned());
        }
        if cookie.chars().any(char::is_control) {
            return Err("sign-in returned invalid cookie characters".to_owned());
        }
        let s = Session::new(cookie.to_owned(), None);
        if s.has_auth_cookie() {
            Ok(s)
        } else {
            Err("sign-in finished without a Google SAPISID cookie".to_owned())
        }
    } else if let Some(rest) = line.strip_prefix("failed ") {
        let msg = rest
            .strip_prefix(expected_nonce)
            .and_then(|s| s.strip_prefix(' '))
            .unwrap_or("sign-in failed");
        Err(crate::error::sanitize_for_ui(msg))
    } else if let Some(rest) = line.strip_prefix("cancelled ")
        && rest == expected_nonce
    {
        Err("Sign-in cancelled.".to_owned())
    } else {
        Err("Sign-in window closed unexpectedly.".to_owned())
    }
}

pub fn spawn_login(done: impl FnOnce(Result<Session, String>) + Send + 'static) {
    let base = platform::data_dir();
    cleanup_stale_login_profiles(&base);
    let seq = PROFILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let profile_dir = base.join(format!("login-profile-{}-{seq}", std::process::id()));
    let _ = platform::create_private_dir(&profile_dir);
    let nonce = make_nonce();

    let done = std::sync::Arc::new(std::sync::Mutex::new(Some(done)));
    let done_thread = std::sync::Arc::clone(&done);
    let thread_profile = profile_dir.clone();

    if let Err(e) = std::thread::Builder::new()
        .name("yt-login".into())
        .spawn(move || {
            let parsed = run_login_child(&thread_profile, &nonce);
            platform::cleanup_dir(&thread_profile);
            if let Some(cb) = done_thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
                cb(parsed);
            }
        })
    {
        platform::cleanup_dir(&profile_dir);
        if let Some(cb) = done.lock().unwrap_or_else(|e| e.into_inner()).take() {
            cb(Err(format!("could not spawn sign-in worker: {e}")));
        }
    }
}

fn run_login_child(profile_dir: &Path, nonce: &str) -> Result<Session, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let mut child = Command::new(exe)
        .arg(LOGIN_FLAG)
        .arg(profile_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start sign-in window: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{nonce}");
    }

    let stdout_pipe = child.stdout.take();
    let stdout_handle =
        std::thread::spawn(move || stdout_pipe.map_or_else(String::new, read_bounded_stdout));

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) if start.elapsed() >= LOGIN_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("Sign-in timed out.".to_owned());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("sign-in process error: {e}"));
            }
        }
    }?;

    let stdout = stdout_handle.join().unwrap_or_default();
    if !status.success() && stdout.trim().is_empty() {
        return Err(format!("sign-in window exited with {status}"));
    }
    parse_login_ipc(&stdout, nonce)
}

pub fn child_main(profile_dir: PathBuf) {
    let mut nonce = String::new();
    let _ = BufReader::new(std::io::stdin().take(256)).read_line(&mut nonce);
    let nonce = nonce.trim();
    if nonce.is_empty() {
        return;
    }
    match run_login_window(profile_dir) {
        Ok(Some(cookie)) => println!("cookie {nonce} {cookie}"),
        Ok(None) => println!("cancelled {nonce}"),
        Err(e) => {
            let safe = crate::error::sanitize_for_ui(&e);
            println!("failed {nonce} {safe}");
        }
    }
}

fn run_login_window(profile_dir: PathBuf) -> Result<Option<String>, String> {
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::platform::run_return::EventLoopExtRunReturn;
    use tao::window::WindowBuilder;
    use wry::{PageLoadEvent, WebContext, WebViewBuilder};

    let mut event_loop = EventLoopBuilder::<()>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Sign in to YouTube — yt-rs")
        .with_inner_size(tao::dpi::LogicalSize::new(500.0, 740.0))
        .build(&event_loop)
        .map_err(|e| format!("login window init: {e}"))?;

    let proxy = event_loop.create_proxy();
    let mut context = WebContext::new(Some(profile_dir));
    let builder =
        platform::configure_login_webview(WebViewBuilder::new_with_web_context(&mut context))
            .with_url(LOGIN_START)
            .with_on_page_load_handler(move |ev, url| {
                if matches!(ev, PageLoadEvent::Finished) && is_youtube_home_finish(&url) {
                    let _ = proxy.send_event(());
                }
            });

    let webview = platform::build_login_webview(builder, &window)?;

    let mut cookie_out: Option<String> = None;
    let mut err_out: Option<String> = None;
    event_loop.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(()) => match platform::read_youtube_cookies(&webview, YOUTUBE_HOME) {
                Ok(pairs) if !pairs.is_empty() => {
                    cookie_out = Some(pairs.join("; "));
                    *flow = ControlFlow::Exit;
                }
                Ok(_) => {}
                Err(e) => {
                    err_out = Some(e);
                    *flow = ControlFlow::Exit;
                }
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
    drop(webview);
    if let Some(e) = err_out {
        return Err(e);
    }
    Ok(cookie_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_login_nonce_and_origin_prefix() {
        assert!(is_youtube_home_finish("https://www.youtube.com/"));
        assert!(is_youtube_home_finish(
            "https://www.youtube.com/?app=desktop"
        ));
        assert!(!is_youtube_home_finish(
            "https://www.youtube.com.evil.example/"
        ));
        assert!(!platform::is_safe_login_navigation(
            "http://www.youtube.com/"
        ));
        assert!(!platform::is_safe_login_navigation("file:///etc/passwd"));
        assert!(platform::is_safe_login_navigation(
            "https://accounts.google.com/ServiceLogin"
        ));

        let err = parse_login_ipc("cookie wrongnonce SAPISID=abc", "expected").unwrap_err();
        assert!(err.contains("nonce"));

        let ok = parse_login_ipc("cookie n1 SAPISID=valid_sid", "n1").unwrap();
        assert_eq!(ok.get_cookie("SAPISID"), Some("valid_sid"));
    }
}
