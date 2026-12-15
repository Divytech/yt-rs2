use crate::api::{
    RemoteTarget, VideoLink, YouTubeLink, is_channel_id, is_playlist_id, is_video_id,
    parse_youtube_link,
};

pub const SCHEME: &str = "yt-rs";
const MAX_URI_LEN: usize = 2048;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeepLinkTarget {
    Open(YouTubeLink),
    EnqueueVideo(String),
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key && !v.is_empty()).then_some(v)
    })
}

fn parse_secs(raw: &str) -> Option<u64> {
    raw.trim_end_matches('s')
        .parse::<u64>()
        .ok()
        .map(|s| s.min(86_400 * 7))
}

/// Strictly parses and validates `yt-rs://` deep links.
///
/// Supported forms:
/// - `yt-rs://watch?v=<id>[&t=<secs>][&list=<playlist>]`
/// - `yt-rs://video/<id>[?t=<secs>]`
/// - `yt-rs://playlist/<id>`
/// - `yt-rs://channel/<UC...|@handle>`
/// - `yt-rs://open?url=<encoded https://youtube.com/...>`
/// - `yt-rs://enqueue?v=<id>`
pub fn parse_deep_link(raw: &str) -> Option<DeepLinkTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_URI_LEN
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    let (scheme, rest) = trimmed.split_once("://")?;
    if !scheme.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    let (path_part, query) = rest.split_once('?').unwrap_or((rest, ""));
    let path_part = path_part.trim_matches('/');
    let mut segs = path_part.split('/');
    let head = segs.next()?.to_ascii_lowercase();
    let tail = segs.next().unwrap_or("");

    match head.as_str() {
        "watch" => {
            let vid = if !tail.is_empty() {
                tail
            } else {
                query_param(query, "v")?
            };
            if !is_video_id(vid) {
                return None;
            }
            let start = query_param(query, "t").and_then(parse_secs);
            let playlist = query_param(query, "list")
                .filter(|id| is_playlist_id(id))
                .map(str::to_owned);
            Some(DeepLinkTarget::Open(YouTubeLink::Video(VideoLink {
                id: vid.to_owned(),
                start,
                playlist,
                is_short: false,
            })))
        }
        "video" => {
            if !is_video_id(tail) {
                return None;
            }
            let start = query_param(query, "t").and_then(parse_secs);
            Some(DeepLinkTarget::Open(YouTubeLink::Video(VideoLink {
                id: tail.to_owned(),
                start,
                playlist: None,
                is_short: false,
            })))
        }
        "playlist" => {
            let id = if !tail.is_empty() {
                tail
            } else {
                query_param(query, "list")?
            };
            if !is_playlist_id(id) {
                return None;
            }
            Some(DeepLinkTarget::Open(YouTubeLink::Remote(
                RemoteTarget::Playlist(id.to_owned()),
            )))
        }
        "channel" => {
            let decoded = percent_decode(tail)?;
            let clean = decoded.trim();
            let valid_handle = clean.starts_with('@')
                && clean.len() >= 3
                && clean.len() <= 64
                && clean[1..]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
            if is_channel_id(clean) || valid_handle {
                Some(DeepLinkTarget::Open(YouTubeLink::Remote(
                    RemoteTarget::Channel(clean.to_owned()),
                )))
            } else {
                None
            }
        }
        "open" => {
            let encoded = query_param(query, "url")?;
            let decoded = percent_decode(encoded)?;
            if !decoded.starts_with("https://") || decoded.chars().any(char::is_control) {
                return None;
            }
            parse_youtube_link(&decoded).map(DeepLinkTarget::Open)
        }
        "enqueue" => {
            let vid = if !tail.is_empty() {
                tail
            } else {
                query_param(query, "v")?
            };
            is_video_id(vid).then(|| DeepLinkTarget::EnqueueVideo(vid.to_owned()))
        }
        _ => None,
    }
}

/// Registers user-scoped `yt-rs://` protocol handler in `HKCU\Software\Classes\yt-rs` on Windows.
/// Never touches `https://`, `http://`, or system-wide browser defaults.
pub fn register_protocol() -> Result<(), String> {
    #[cfg(windows)]
    {
        win_reg::register()
    }
    #[cfg(not(windows))]
    {
        Err("Protocol registration is currently implemented for Windows (HKCU) only.".into())
    }
}

/// Removes user-scoped `yt-rs://` protocol registration.
pub fn unregister_protocol() -> Result<(), String> {
    #[cfg(windows)]
    {
        win_reg::unregister()
    }
    #[cfg(not(windows))]
    {
        Err("Protocol unregistration is currently implemented for Windows (HKCU) only.".into())
    }
}

/// Checks whether `yt-rs://` is currently registered under user scope.
pub fn is_protocol_registered() -> bool {
    #[cfg(windows)]
    {
        win_reg::is_registered()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(windows)]
mod win_reg {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    use crate::platform::to_wide;

    type HKEY = *mut c_void;
    const HKEY_CURRENT_USER: HKEY = 0x8000_0001usize as HKEY;
    const KEY_READ: u32 = 0x20019;
    const KEY_WRITE: u32 = 0x20006;
    const REG_SZ: u32 = 1;
    const ERROR_SUCCESS: i32 = 0;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegCreateKeyExW(
            hkey: HKEY,
            sub_key: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam: u32,
            security: *const c_void,
            result: *mut HKEY,
            disposition: *mut u32,
        ) -> i32;
        fn RegOpenKeyExW(
            hkey: HKEY,
            sub_key: *const u16,
            options: u32,
            sam: u32,
            result: *mut HKEY,
        ) -> i32;
        fn RegSetValueExW(
            hkey: HKEY,
            value_name: *const u16,
            reserved: u32,
            typ: u32,
            data: *const u8,
            cb_data: u32,
        ) -> i32;
        fn RegDeleteTreeW(hkey: HKEY, sub_key: *const u16) -> i32;
        fn RegCloseKey(hkey: HKEY) -> i32;
    }

    fn set_sz(sub_key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
        let sub_w = to_wide(sub_key);
        let mut hkey: HKEY = null_mut();
        // SAFETY: Valid NUL-terminated UTF-16 subkey path under HKCU.
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                sub_w.as_ptr(),
                0,
                null(),
                0,
                KEY_WRITE,
                null(),
                &raw mut hkey,
                null_mut(),
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(format!("RegCreateKeyExW failed ({rc})"));
        }
        let name_w = name.map(to_wide);
        let val_w = to_wide(value);
        let bytes = (val_w.len() * 2) as u32;
        // SAFETY: `hkey` is open and `val_w` stays alive across `RegSetValueExW`.
        let set_rc = unsafe {
            let r = RegSetValueExW(
                hkey,
                name_w.as_ref().map_or(null(), |v| v.as_ptr()),
                0,
                REG_SZ,
                val_w.as_ptr().cast(),
                bytes,
            );
            RegCloseKey(hkey);
            r
        };
        if set_rc != ERROR_SUCCESS {
            Err(format!("RegSetValueExW failed ({set_rc})"))
        } else {
            Ok(())
        }
    }

    pub fn register() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
        let exe_str = exe
            .to_str()
            .ok_or_else(|| "executable path is not valid UTF-8".to_owned())?;
        set_sz(r"Software\Classes\yt-rs", None, "URL:yt-rs Protocol")?;
        set_sz(r"Software\Classes\yt-rs", Some("URL Protocol"), "")?;
        set_sz(
            r"Software\Classes\yt-rs\shell\open\command",
            None,
            &format!("\"{exe_str}\" --url \"%1\""),
        )?;
        Ok(())
    }

    pub fn unregister() -> Result<(), String> {
        let sub_w = to_wide(r"Software\Classes\yt-rs");
        // SAFETY: Deletes only our own user-scoped `HKCU\Software\Classes\yt-rs` key tree.
        let rc = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, sub_w.as_ptr()) };
        // ERROR_FILE_NOT_FOUND (2) means already unregistered.
        if rc == ERROR_SUCCESS || rc == 2 {
            Ok(())
        } else {
            Err(format!("RegDeleteTreeW failed ({rc})"))
        }
    }

    pub fn is_registered() -> bool {
        let sub_w = to_wide(r"Software\Classes\yt-rs\shell\open\command");
        let mut hkey: HKEY = null_mut();
        // SAFETY: Read-only HKCU key existence probe.
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                sub_w.as_ptr(),
                0,
                KEY_READ,
                &raw mut hkey,
            )
        };
        if rc == ERROR_SUCCESS {
            // SAFETY: Close successfully opened HKEY.
            unsafe { RegCloseKey(hkey) };
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_yt_rs_deep_links_and_blocks_injection() {
        assert_eq!(
            parse_deep_link("yt-rs://watch?v=5C_HPTJg5ek&t=95s"),
            Some(DeepLinkTarget::Open(YouTubeLink::Video(VideoLink {
                id: "5C_HPTJg5ek".into(),
                start: Some(95),
                playlist: None,
                is_short: false,
            })))
        );
        assert_eq!(
            parse_deep_link("yt-rs://video/5C_HPTJg5ek?t=12"),
            Some(DeepLinkTarget::Open(YouTubeLink::Video(VideoLink {
                id: "5C_HPTJg5ek".into(),
                start: Some(12),
                playlist: None,
                is_short: false,
            })))
        );
        assert_eq!(
            parse_deep_link("yt-rs://playlist/PL1234567890abcdef"),
            Some(DeepLinkTarget::Open(YouTubeLink::Remote(
                RemoteTarget::Playlist("PL1234567890abcdef".into())
            )))
        );
        assert_eq!(
            parse_deep_link("yt-rs://channel/@Fireship"),
            Some(DeepLinkTarget::Open(YouTubeLink::Remote(
                RemoteTarget::Channel("@Fireship".into())
            )))
        );
        assert_eq!(
            parse_deep_link("yt-rs://enqueue?v=5C_HPTJg5ek"),
            Some(DeepLinkTarget::EnqueueVideo("5C_HPTJg5ek".into()))
        );
        assert_eq!(
            parse_deep_link("yt-rs://open?url=https%3A%2F%2Fyoutu.be%2F5C_HPTJg5ek%3Ft%3D30"),
            Some(DeepLinkTarget::Open(YouTubeLink::Video(VideoLink {
                id: "5C_HPTJg5ek".into(),
                start: Some(30),
                playlist: None,
                is_short: false,
            })))
        );

        // Reject unsafe schemes, control chars, shell metacharacters, and non-YouTube URLs.
        assert!(parse_deep_link("yt-rs://open?url=javascript%3Aalert(1)").is_none());
        assert!(parse_deep_link("yt-rs://open?url=file%3A%2F%2F%2FC%3A%2FWindows").is_none());
        assert!(
            parse_deep_link(
                "yt-rs://open?url=http%3A%2F%2Fyoutube.com%2Fwatch%3Fv%3D5C_HPTJg5ek"
            )
            .is_none()
        );
        assert!(parse_deep_link("yt-rs://watch?v=5C_HPTJg5ek\r\ncalc.exe").is_none());
        assert!(parse_deep_link("yt-rs://channel/@bad;calc").is_none());
        assert!(parse_deep_link("https://youtube.com/watch?v=5C_HPTJg5ek").is_none());
    }
}
