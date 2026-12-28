use std::fmt;

/// Structured application error categories isolating internal details from UI messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppError {
    Network(String),
    Auth(String),
    Playback(String),
    Parse(String),
    Unavailable(String),
    Storage(String),
    Cancelled,
}

impl AppError {
    pub fn from_reqwest(context: &str, err: reqwest::Error) -> Self {
        let status = err.status().map(|s| s.as_u16());
        let is_decode = err.is_decode();
        let clean = err.without_url().to_string();
        match status {
            Some(401 | 403) => {
                Self::Auth(format!("{context}: HTTP authentication rejected ({clean})"))
            }
            Some(404 | 410) => {
                Self::Unavailable(format!("{context}: content unavailable ({clean})"))
            }
            _ if is_decode => Self::Parse(format!("{context}: malformed payload ({clean})")),
            _ => Self::Network(format!("{context}: {clean}")),
        }
    }

    pub fn classify_player(raw: &str) -> Self {
        let lower = raw.to_ascii_lowercase();
        if lower.contains("login_required") || lower.contains("sign in") {
            Self::Auth(raw.to_owned())
        } else if lower.contains("unplayable")
            || lower.contains("unavailable")
            || lower.contains("private")
            || lower.contains("playabilitystatus")
        {
            Self::Unavailable(raw.to_owned())
        } else {
            Self::Playback(raw.to_owned())
        }
    }

    /// True for transport/offline/DNS/timeout/connection failures (not HTTP 5xx/4xx).
    pub fn is_connection_error(&self) -> bool {
        match self {
            Self::Network(msg) => {
                let lower = msg.to_ascii_lowercase();
                !lower.contains("http status server error")
                    && !lower.contains("http status client error")
            }
            _ => false,
        }
    }

    /// Understandable, secret-free message suitable for the UI error banner.
    pub fn user_message(&self) -> String {
        match self {
            Self::Network(msg) => sanitize_for_ui(&format!("Network error: {msg}")),
            Self::Auth(_) => {
                "Sign-in required or session expired — try signing in again.".to_owned()
            }
            Self::Playback(msg) => sanitize_for_ui(&format!("Playback failed: {msg}")),
            Self::Parse(_) => "YouTube returned an unexpected response format.".to_owned(),
            Self::Unavailable(msg) => {
                let reason = msg
                    .strip_prefix("playabilityStatus ")
                    .and_then(|s| s.split_once(": "))
                    .map_or(msg.as_str(), |(_, detail)| detail);
                sanitize_for_ui(reason)
            }
            Self::Storage(msg) => sanitize_for_ui(&format!("Storage error: {msg}")),
            Self::Cancelled => String::new(),
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(m)
            | Self::Auth(m)
            | Self::Playback(m)
            | Self::Parse(m)
            | Self::Unavailable(m)
            | Self::Storage(m) => f.write_str(&sanitize_for_ui(m)),
            Self::Cancelled => f.write_str("operation cancelled"),
        }
    }
}

impl std::error::Error for AppError {}

/// Strips URLs/query strings (which may contain signed tokens), auth headers/cookies,
/// and control chars before UI display or log persistence.
pub fn sanitize_for_ui(raw: &str) -> String {
    sanitize_log_text(raw, 220)
}

/// Redacts inline URLs (`https://...`, `http://...`), auth cookies/headers, and control chars.
pub fn sanitize_log_text(raw: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_len));
    let mut rest = raw;
    while let Some(idx) = rest.find(" for url (") {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + " for url (".len()..];
        if let Some(close) = after.find(')') {
            rest = &after[close + 1..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);

    let redacted_urls = redact_inline_urls(&out);
    let redacted_secrets = redact_secret_tokens(&redacted_urls);
    redacted_secrets
        .chars()
        .map(|c| if c.is_control() && c != ' ' { ' ' } else { c })
        .take(max_len)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn redact_inline_urls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let next_https = rest.find("https://");
        let next_http = rest.find("http://");
        let idx = match (next_https, next_http) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) | (None, Some(a)) => a,
            (None, None) => {
                out.push_str(rest);
                break;
            }
        };
        out.push_str(&rest[..idx]);
        let url_part = &rest[idx..];
        let end = url_part
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | '>' | ','))
            .unwrap_or(url_part.len());
        out.push_str("[redacted-url]");
        rest = &url_part[end..];
    }
    out
}

fn redact_marker_group(
    input: &str,
    markers: &[&str],
    check_boundary: bool,
    stop_chars: &[char],
) -> String {
    let mut cur = input.to_owned();
    for &marker in markers {
        let lower_marker = marker.to_ascii_lowercase();
        let mut out = String::with_capacity(cur.len());
        let mut offset = 0;
        let lower = cur.to_ascii_lowercase();
        while let Some(rel) = lower[offset..].find(&lower_marker) {
            let start = offset + rel;
            if check_boundary && start > 0 {
                let prev = cur.as_bytes()[start - 1];
                if prev.is_ascii_alphanumeric() || prev == b'_' || prev == b'-' {
                    out.push_str(&cur[offset..start + marker.len()]);
                    offset = start + marker.len();
                    continue;
                }
            }
            out.push_str(&cur[offset..start]);
            out.push_str(marker);
            out.push_str("[redacted]");
            let after = start + marker.len();
            let stop_rel = cur[after..].find(stop_chars).unwrap_or(cur.len() - after);
            offset = after + stop_rel;
        }
        out.push_str(&cur[offset..]);
        cur = out;
    }
    cur
}

fn redact_secret_tokens(input: &str) -> String {
    const HEADER_MARKERS: [&str; 5] = [
        "Authorization:",
        "Cookie:",
        "Set-Cookie:",
        "X-Goog-Visitor-Id:",
        "X-Goog-AuthUser:",
    ];
    const SCHEME_MARKERS: [&str; 4] = [
        "SAPISID1PHASH ",
        "SAPISID3PHASH ",
        "SAPISIDHASH ",
        "Bearer ",
    ];
    const TOKEN_MARKERS: [&str; 22] = [
        "__Secure-1PAPISID=",
        "__Secure-3PAPISID=",
        "__Secure-1PSIDCC=",
        "__Secure-3PSIDCC=",
        "__Secure-1PSIDTS=",
        "__Secure-3PSIDTS=",
        "__Secure-1PSID=",
        "__Secure-3PSID=",
        "VISITOR_INFO1_LIVE=",
        "LOGIN_INFO=",
        "SAPISID=",
        "APISID=",
        "SIDCC=",
        "HSID=",
        "SSID=",
        "LSID=",
        "OSID=",
        "SID=",
        "signature=",
        "lsig=",
        "sig=",
        "key=",
    ];
    let step1 = redact_marker_group(input, &HEADER_MARKERS, true, &[';', '\n', '\r', '"', '\'']);
    let step2 = redact_marker_group(
        &step1,
        &SCHEME_MARKERS,
        true,
        &[' ', '\t', ';', '&', '\n', '\r', '"', '\''],
    );
    redact_marker_group(
        &step2,
        &TOKEN_MARKERS,
        true,
        &[' ', '\t', ';', '&', '\n', '\r', '"', '\'', ',', ')'],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_urls_and_controls_from_ui_messages() {
        let raw = "caption fetch failed: error sending request for url (https://www.youtube.com/api/timedtext?signature=SECRET&key=yt8): connection reset\n\t";
        let clean = sanitize_for_ui(raw);
        assert!(!clean.contains("SECRET"));
        assert!(!clean.contains("timedtext"));
        assert!(clean.contains("caption fetch failed: error sending request"));
        assert!(clean.contains("connection reset"));
    }

    #[test]
    fn redacts_inline_signed_urls_and_auth_cookies_in_logs() {
        let raw = "mpv stream error on https://rr1---sn.googlevideo.com/videoplayback?sig=TOPSECRET&ip=1.2.3.4 Cookie: SAPISID=abc123; SID=xyz";
        let clean = sanitize_log_text(raw, 512);
        assert!(!clean.contains("TOPSECRET"));
        assert!(!clean.contains("abc123"));
        assert!(!clean.contains("xyz"));
        assert!(!clean.contains("googlevideo.com"));
        assert!(clean.contains("[redacted-url]"));
        assert!(clean.contains("[redacted]"));
    }

    #[test]
    fn redacts_extended_google_cookies_headers_and_query_tokens_without_prefix_mangling() {
        let raw = "err X-Goog-Visitor-Id: CgtVIS123; Bearer TOK999; __Secure-1PSIDTS=TSSEC&LOGIN_INFO=LISEC&sig=SIGSEC&lsig=LSIGSEC&key=AIzaSEC&ok=normal";
        let clean = sanitize_log_text(raw, 512);
        for leaked in [
            "CgtVIS123",
            "TOK999",
            "TSSEC",
            "LISEC",
            "SIGSEC",
            "LSIGSEC",
            "AIzaSEC",
        ] {
            assert!(!clean.contains(leaked), "leaked secret {leaked} in {clean}");
        }
        assert!(clean.contains("ok=normal"));
        assert!(!clean.contains("[redacted][redacted]"));
    }

    #[test]
    fn user_messages_hide_raw_tokens_and_suppress_cancellation() {
        assert!(AppError::Cancelled.user_message().is_empty());
        let net = AppError::Network(
            "fetch failed for url (https://rr1.googlevideo.com/videoplayback?sig=LEAK)".into(),
        );
        let msg = net.user_message();
        assert!(!msg.contains("LEAK"));
        assert!(msg.starts_with("Network error:"));
        assert!(
            AppError::classify_player("playabilityStatus LOGIN_REQUIRED: Sign in")
                .user_message()
                .contains("Sign-in")
        );
    }

    #[test]
    fn classifies_connection_errors_separately_from_http_status_errors() {
        assert!(AppError::Network("browse: error sending request".into()).is_connection_error());
        assert!(AppError::Network("browse: operation timed out".into()).is_connection_error());
        assert!(
            AppError::Network("guest subscription uploads unavailable".into())
                .is_connection_error()
        );
        assert!(
            !AppError::Network("browse: HTTP status server error (503 Service Unavailable)".into())
                .is_connection_error()
        );
        assert!(
            !AppError::Network("browse: HTTP status client error (429 Too Many Requests)".into())
                .is_connection_error()
        );
        assert!(!AppError::Auth("unauthorized".into()).is_connection_error());
        assert!(!AppError::Storage("db error".into()).is_connection_error());
        assert!(!AppError::Cancelled.is_connection_error());
    }
}
