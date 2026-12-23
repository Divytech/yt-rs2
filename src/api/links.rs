use reqwest::Url;

use super::is_video_id;

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum RemoteTarget {
    Channel(String),
    Playlist(String),
}

impl RemoteTarget {
    pub fn url(&self) -> String {
        match self {
            Self::Channel(id) if id.starts_with('@') => format!("https://www.youtube.com/{id}"),
            Self::Channel(id) if id.starts_with("c/") || id.starts_with("user/") => {
                format!("https://www.youtube.com/{id}")
            }
            Self::Channel(id) => format!("https://www.youtube.com/channel/{id}"),
            Self::Playlist(id) => format!("https://www.youtube.com/playlist?list={id}"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VideoLink {
    pub id: String,
    pub start: Option<u64>,
    pub playlist: Option<String>,
    pub is_short: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum YouTubeLink {
    Video(VideoLink),
    Remote(RemoteTarget),
}

fn safe_id(value: &str, bounds: std::ops::RangeInclusive<usize>) -> bool {
    bounds.contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub fn is_channel_id(value: &str) -> bool {
    value.starts_with("UC") && safe_id(value, 24..=24)
}

pub fn is_playlist_id(value: &str) -> bool {
    safe_id(value, 2..=128)
}

fn is_direct_playlist_id(value: &str) -> bool {
    is_playlist_id(value)
        && ((value.starts_with("PL") && value.len() >= 16)
            || (value.starts_with("OLAK5uy_") && value.len() >= 16)
            || (value.starts_with("UU") && value.len() == 24))
}

fn percent_decode(segment: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(segment.len());
    let raw = segment.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' {
            let hex = raw.get(i + 1..i + 3)?;
            let val = u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?;
            bytes.push(val);
            i += 3;
        } else {
            bytes.push(raw[i]);
            i += 1;
        }
    }
    let decoded = String::from_utf8(bytes).ok()?;
    (!decoded
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '?' | '#' | '&')))
    .then_some(decoded)
}

fn is_vanity_slug(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && !value
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '?' | '#' | '&'))
}

fn is_handle(value: &str) -> bool {
    value.strip_prefix('@').is_some_and(|handle| {
        let count = handle.chars().count();
        (3..=30).contains(&count)
            && handle.chars().all(|c| {
                !c.is_control() && !c.is_whitespace() && !matches!(c, '/' | '?' | '#' | '&')
            })
    })
}

pub fn sanitize_external_https_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
        return None;
    }
    let normalized = if let Some(rest) = trimmed.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        trimmed.to_owned()
    };
    let url = Url::parse(&normalized).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str()?;
    (!host.is_empty() && host.contains('.')).then(|| url.into())
}

pub fn sanitize_image_url(raw: &str) -> Option<String> {
    let sanitized = sanitize_external_https_url(raw)?;
    let url = Url::parse(&sanitized).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let allowed = matches!(
        host.as_str(),
        "i.ytimg.com"
            | "i1.ytimg.com"
            | "i2.ytimg.com"
            | "i3.ytimg.com"
            | "i4.ytimg.com"
            | "i9.ytimg.com"
            | "s.ytimg.com"
            | "yt3.ggpht.com"
            | "yt3.googleusercontent.com"
            | "lh3.googleusercontent.com"
            | "lh4.googleusercontent.com"
            | "lh5.googleusercontent.com"
            | "lh6.googleusercontent.com"
    ) || host.ends_with(".ytimg.com")
        || host.ends_with(".ggpht.com")
        || host.ends_with(".googleusercontent.com")
        || (cfg!(test) && host == "example.invalid");
    allowed.then_some(sanitized)
}

fn start_time(input: &str) -> Option<u64> {
    let input = input.strip_prefix("t=").unwrap_or(input);
    let input = input.split('&').next().unwrap_or(input);
    if let Ok(seconds) = input.parse() {
        return Some(seconds);
    }
    let mut rest = input;
    let mut total: u64 = 0;
    for (unit, multiplier) in [('h', 3600), ('m', 60), ('s', 1)] {
        if let Some((number, after)) = rest.split_once(unit) {
            total = total.checked_add(number.parse::<u64>().ok()?.checked_mul(multiplier)?)?;
            rest = after;
        }
    }
    (rest.is_empty() && !input.is_empty()).then_some(total)
}

pub fn parse_youtube_link(input: &str) -> Option<YouTubeLink> {
    let input = input.trim();
    if is_video_id(input) {
        return Some(YouTubeLink::Video(VideoLink {
            id: input.into(),
            ..Default::default()
        }));
    }
    if is_channel_id(input) || is_handle(input) {
        return Some(YouTubeLink::Remote(RemoteTarget::Channel(input.into())));
    }
    if is_direct_playlist_id(input) {
        return Some(YouTubeLink::Remote(RemoteTarget::Playlist(input.into())));
    }
    let url = Url::parse(input).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let path: Vec<_> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let query = |key| {
        url.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, val)| val.into_owned())
    };
    let playlist = query("list").filter(|id| is_playlist_id(id));
    let mut is_short = false;
    let id = match (host.as_str(), path.as_slice()) {
        ("youtu.be", [id]) => (*id).to_owned(),
        ("youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com", path) => {
            match path {
                ["watch"] => query("v")?,
                ["shorts", id] => {
                    is_short = true;
                    (*id).to_owned()
                }
                ["live" | "embed" | "v" | "e", id] => (*id).to_owned(),
                ["channel", id, ..] if is_channel_id(id) => {
                    return Some(YouTubeLink::Remote(RemoteTarget::Channel((*id).into())));
                }
                ["c" | "user", raw, ..] => {
                    let prefix = path[0];
                    let decoded = percent_decode(raw)?;
                    if !is_vanity_slug(&decoded) {
                        return None;
                    }
                    return Some(YouTubeLink::Remote(RemoteTarget::Channel(format!(
                        "{prefix}/{decoded}"
                    ))));
                }
                [handle, ..] if handle.starts_with('@') => {
                    let decoded = percent_decode(handle)?;
                    if !is_handle(&decoded) {
                        return None;
                    }
                    return Some(YouTubeLink::Remote(RemoteTarget::Channel(decoded)));
                }
                ["playlist"] => {
                    return Some(YouTubeLink::Remote(RemoteTarget::Playlist(playlist?)));
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    let start = query("t").or_else(|| query("start"));
    is_video_id(&id).then(|| {
        YouTubeLink::Video(VideoLink {
            id,
            start: start
                .as_deref()
                .or_else(|| url.fragment().filter(|s| s.starts_with("t=")))
                .and_then(start_time),
            playlist,
            is_short,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_link_context_and_restricts_origins() {
        let link = parse_youtube_link("https://youtu.be/aqz-KE-bpKQ?list=PL12345&t=1h2m3s");
        assert_eq!(
            link,
            Some(YouTubeLink::Video(VideoLink {
                id: "aqz-KE-bpKQ".into(),
                start: Some(3723),
                playlist: Some("PL12345".into()),
                is_short: false,
            }))
        );
        assert_eq!(
            parse_youtube_link("https://www.youtube.com/@YouTube/videos"),
            Some(YouTubeLink::Remote(RemoteTarget::Channel(
                "@YouTube".into()
            )))
        );
        for invalid in [
            "https://fake.test/?v=aqz-KE-bpKQ",
            "https://youtube.com@fake.test/watch?v=aqz-KE-bpKQ",
            "https://www.youtube.com.evil.test/shorts/aqz-KE-bpKQ",
            "file:///watch?v=aqz-KE-bpKQ",
            "https://www.youtube.com:8443/watch?v=aqz-KE-bpKQ",
            "https://youtu.be/aqz-KE-bpKQ/extra",
        ] {
            assert_eq!(parse_youtube_link(invalid), None);
        }
    }

    #[test]
    fn parses_all_youtube_url_forms_handles_and_rejects_malformed() {
        assert_eq!(
            parse_youtube_link("https://www.youtube.com/embed/aqz-KE-bpKQ#t=45"),
            Some(YouTubeLink::Video(VideoLink {
                id: "aqz-KE-bpKQ".into(),
                start: Some(45),
                playlist: None,
                is_short: false,
            }))
        );
        assert_eq!(
            parse_youtube_link("https://www.youtube.com/v/aqz-KE-bpKQ?start=12"),
            Some(YouTubeLink::Video(VideoLink {
                id: "aqz-KE-bpKQ".into(),
                start: Some(12),
                playlist: None,
                is_short: false,
            }))
        );
        assert_eq!(
            parse_youtube_link("https://www.youtube.com/e/aqz-KE-bpKQ"),
            Some(YouTubeLink::Video(VideoLink {
                id: "aqz-KE-bpKQ".into(),
                start: None,
                playlist: None,
                is_short: false,
            }))
        );
        assert_eq!(
            parse_youtube_link("https://m.youtube.com/shorts/aqz-KE-bpKQ?t=9"),
            Some(YouTubeLink::Video(VideoLink {
                id: "aqz-KE-bpKQ".into(),
                start: Some(9),
                playlist: None,
                is_short: true,
            }))
        );
        assert_eq!(
            parse_youtube_link("https://www.youtube.com/c/C%2B%2BWeekly"),
            Some(YouTubeLink::Remote(RemoteTarget::Channel(
                "c/C++Weekly".into()
            )))
        );
        assert_eq!(
            parse_youtube_link("https://www.youtube.com/user/MKBHD"),
            Some(YouTubeLink::Remote(RemoteTarget::Channel(
                "user/MKBHD".into()
            )))
        );
        assert_eq!(
            parse_youtube_link("https://www.youtube.com/@%E3%82%AB%E3%83%AC%E3%83%BC/videos"),
            Some(YouTubeLink::Remote(RemoteTarget::Channel("@カレー".into())))
        );
        assert_eq!(
            parse_youtube_link("OLAK5uy_abc123456"),
            Some(YouTubeLink::Remote(RemoteTarget::Playlist(
                "OLAK5uy_abc123456".into()
            )))
        );
        assert_eq!(
            sanitize_external_https_url("https://example.org/docs?a=1"),
            Some("https://example.org/docs?a=1".into())
        );
        assert_eq!(sanitize_external_https_url("http://example.org/"), None);
        assert_eq!(sanitize_external_https_url("javascript:alert(1)"), None);
        assert_eq!(sanitize_image_url("http://i.ytimg.com/vi/a/hq.jpg"), None);
        assert_eq!(
            sanitize_image_url("https://evil.example.org/avatar.png"),
            None
        );
        assert!(sanitize_image_url("https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg").is_some());
    }
}
