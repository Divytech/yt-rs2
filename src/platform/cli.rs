use std::path::Path;

use crate::api::parse_youtube_link;
use crate::platform::deeplink::parse_deep_link;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliLaunch {
    pub target: Option<String>,
    pub start_secs: Option<u64>,
    pub enqueue: bool,
    pub pip: bool,
    pub minimized: bool,
    pub autostart: bool,
    pub profile: Option<String>,
    pub private: bool,
    pub new_instance: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Run(CliLaunch),
    PrintHelp(String),
    PrintVersion(String),
    RegisterProtocol,
    UnregisterProtocol,
    Error(String),
}

pub fn help_text() -> String {
    format!(
        "yt-rs {APP_VERSION} — Native YouTube desktop client\n\
         \n\
         USAGE:\n\
           yt-rs [OPTIONS] [URL | VIDEO_ID | yt-rs://URI | SEARCH_QUERY]\n\
         \n\
         OPTIONS:\n\
           --url <TARGET>          Open a YouTube URL, video ID, or yt-rs:// URI\n\
           --playlist <ID>         Open a YouTube playlist by ID\n\
           --t, --start <SECS>     Start playback at timestamp in seconds\n\
           --enqueue               Add target video to playback queue\n\
           --pip                   Start or open target in Picture-in-Picture mode\n\
           --minimized             Start minimized / hidden (tray if enabled)\n\
           --profile <ID|NAME>     Launch using a specific local profile\n\
           --private               Start in Private Session (no local history writes)\n\
           --new-instance          Bypass single-instance forwarding and open a new window\n\
           --register-protocol     Register user-scoped yt-rs:// protocol handler\n\
           --unregister-protocol   Remove user-scoped yt-rs:// protocol handler\n\
           --probe [TARGET]        Run headless stream diagnostic probe\n\
           -V, --version           Print version and exit\n\
           -h, --help              Print help and exit\n"
    )
}

fn has_unsafe_control(s: &str) -> bool {
    s.len() > 2048 || s.chars().any(char::is_control)
}

fn has_uri_scheme(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once(':') else {
        return false;
    };
    if scheme.is_empty() || rest.is_empty() || rest.starts_with(char::is_whitespace) {
        return false;
    }
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

pub fn parse_cli(args: &[String]) -> CliAction {
    let mut launch = CliLaunch::default();
    let mut positional = Vec::new();
    let mut explicit_url = false;
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        if has_unsafe_control(arg) {
            return CliAction::Error("Invalid or oversized CLI argument.".into());
        }
        match arg.as_str() {
            "-h" | "--help" => return CliAction::PrintHelp(help_text()),
            "-V" | "--version" => {
                return CliAction::PrintVersion(format!("yt-rs {APP_VERSION}"));
            }
            "--register-protocol" => return CliAction::RegisterProtocol,
            "--unregister-protocol" => return CliAction::UnregisterProtocol,
            "--enqueue" => launch.enqueue = true,
            "--pip" => launch.pip = true,
            "--minimized" => launch.minimized = true,
            "--autostart" => launch.autostart = true,
            "--private" => launch.private = true,
            "--new-instance" => launch.new_instance = true,
            "--url" => {
                let Some(val) = args.get(i + 1) else {
                    return CliAction::Error("--url requires a value.".into());
                };
                if has_unsafe_control(val) || val.trim().is_empty() {
                    return CliAction::Error("Invalid --url value.".into());
                }
                launch.target = Some(val.trim().to_owned());
                explicit_url = true;
                i += 1;
            }
            "--playlist" => {
                let Some(val) = args.get(i + 1) else {
                    return CliAction::Error("--playlist requires an ID.".into());
                };
                let clean = val.trim();
                if !crate::api::is_playlist_id(clean) {
                    return CliAction::Error("Invalid YouTube playlist ID.".into());
                }
                launch.target = Some(format!("https://www.youtube.com/playlist?list={clean}"));
                i += 1;
            }
            "--t" | "--start" => {
                let Some(val) = args.get(i + 1) else {
                    return CliAction::Error("--start requires seconds.".into());
                };
                let Ok(secs) = val.trim().parse::<u64>() else {
                    return CliAction::Error("Invalid --start timestamp.".into());
                };
                launch.start_secs = Some(secs.min(86_400 * 7));
                i += 1;
            }
            "--profile" => {
                let Some(val) = args.get(i + 1) else {
                    return CliAction::Error("--profile requires an ID or name.".into());
                };
                let clean = val.trim();
                if clean.is_empty() || clean.len() > 64 || clean.chars().any(char::is_control) {
                    return CliAction::Error("Invalid --profile argument.".into());
                }
                launch.profile = Some(clean.to_owned());
                i += 1;
            }
            other => {
                if let Some(val) = other.strip_prefix("--url=") {
                    if has_unsafe_control(val) || val.trim().is_empty() {
                        return CliAction::Error("Invalid --url value.".into());
                    }
                    launch.target = Some(val.trim().to_owned());
                    explicit_url = true;
                } else if let Some(val) = other.strip_prefix("--start=") {
                    let Ok(secs) = val.trim().parse::<u64>() else {
                        return CliAction::Error("Invalid --start timestamp.".into());
                    };
                    launch.start_secs = Some(secs.min(86_400 * 7));
                } else if let Some(val) = other.strip_prefix("--profile=") {
                    let clean = val.trim();
                    if clean.is_empty() || clean.len() > 64 || clean.chars().any(char::is_control) {
                        return CliAction::Error("Invalid --profile argument.".into());
                    }
                    launch.profile = Some(clean.to_owned());
                } else if other.starts_with("--") {
                    return CliAction::Error(format!("Unknown option: {other}"));
                } else {
                    positional.push(other);
                }
            }
        }
        i += 1;
    }

    if launch.target.is_none() && !positional.is_empty() {
        let joined = positional.join(" ").trim().to_owned();
        if !joined.is_empty() {
            launch.target = Some(joined);
        }
    }

    // Validate explicit yt-rs:// or URL targets early so malformed schemes fail safely.
    if let Some(target) = &launch.target
        && (explicit_url || target.contains("://") || has_uri_scheme(target))
        && parse_deep_link(target).is_none()
        && parse_youtube_link(target).is_none()
    {
        return CliAction::Error(format!("Unsupported or invalid URI target: {target}"));
    }

    CliAction::Run(launch)
}

/// Validates dropped file paths strictly against allowed library import extensions.
/// Rejects executables, scripts, and unknown file types.
pub fn is_allowed_drop_file(path: impl AsRef<Path>) -> bool {
    let Some(ext) = path.as_ref().extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "json" | "csv" | "db" | "ytdb"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags_and_rejects_bad_uris() {
        let args: Vec<String> = [
            "--url",
            "https://youtu.be/5C_HPTJg5ek",
            "--start",
            "42",
            "--pip",
            "--private",
            "--profile",
            "Work",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let CliAction::Run(launch) = parse_cli(&args) else {
            panic!("expected Run");
        };
        assert_eq!(
            launch.target.as_deref(),
            Some("https://youtu.be/5C_HPTJg5ek")
        );
        assert_eq!(launch.start_secs, Some(42));
        assert!(launch.pip);
        assert!(launch.private);
        assert_eq!(launch.profile.as_deref(), Some("Work"));

        let bad: Vec<String> = vec!["--url".into(), "javascript:alert(1)".into()];
        assert!(matches!(parse_cli(&bad), CliAction::Error(_)));

        let help: Vec<String> = vec!["--help".into()];
        assert!(matches!(parse_cli(&help), CliAction::PrintHelp(_)));

        let ver: Vec<String> = vec!["--version".into()];
        assert!(matches!(parse_cli(&ver), CliAction::PrintVersion(_)));
    }

    #[test]
    fn drop_file_allowlist_blocks_executables() {
        assert!(is_allowed_drop_file(Path::new("subs.csv")));
        assert!(is_allowed_drop_file(Path::new("backup.json")));
        assert!(!is_allowed_drop_file(Path::new("payload.exe")));
        assert!(!is_allowed_drop_file(Path::new("script.ps1")));
        assert!(!is_allowed_drop_file(Path::new("script.bat")));
    }
}
