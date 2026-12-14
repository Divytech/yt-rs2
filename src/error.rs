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

    /// Understandable, secret-free message suitable for the UI error banner.
    pub fn user_message(&self) -> String {
        match self {
            Self::Network(msg) => sanitize_for_ui(&format!("Network error: {msg}")),
            Self::Auth(_) => {
                "Sign-in required or session expired — try signing in again.".to_owned()
            }
            Self::Playback(msg) => sanitize_for_ui(&format!("Playback failed: {msg}")),
            Self::Parse(_) => "YouTube returned an unexpected response format.".to_owned(),
            Self::Unavailable(msg) => sanitize_for_ui(msg),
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

/// Strips URLs/query strings (which may contain signed tokens) and control chars before UI display.
pub fn sanitize_for_ui(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(220));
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
    out.chars()
        .map(|c| if c.is_control() && c != ' ' { ' ' } else { c })
        .take(220)
        .collect::<String>()
        .trim()
        .to_owned()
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
}
