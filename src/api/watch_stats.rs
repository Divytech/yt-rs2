//! FP4.6B — Google account watch-history synchronization (upstream reporting).
//!
//! Videos watched while signed in previously landed only in Local History because the
//! app never told YouTube the account played them: the stream resolver deliberately uses
//! anonymous clients for playback URLs, and nothing pinged the videostats endpoint the
//! web player uses to record a watch. This module reports genuine playback starts to
//! the currently authenticated account:
//!
//! 1. A signed-in WEB-client `player` request (carrying the current player's
//!    `signatureTimestamp`, resolved from `iframe_api` + the player script) yields the
//!    per-play `playbackTracking.videostatsPlaybackUrl.baseUrl`.
//! 2. A single credentialed GET to that URL with `ver=2`, `c=WEB`, and a fresh 16-char
//!    client playback nonce (`cpn`) records the watch in the account's history.
//!
//! Only the playback-start ping is sent; the web player's periodic
//! `videostatsWatchtimeUrl` watchtime pings (`st`/`et`/`rt`) are not reported yet.
//! // ponytail: watch-time statistics pings are not sent; upgrade when account
//! // watch-time stats or "continue watching" positions matter.
//!
//! Failures are honest and quiet: they surface as `Err` for the caller to log and never
//! interrupt playback, and no history entry is fabricated.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::Client;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::api::innertube::{
    InnerTubeSession, TIMEOUT, WEB_UA, YOUTUBE, is_trusted_youtube_https_url, read_bounded_bytes,
};
use crate::api::models::is_video_id;
use crate::error::AppError;

/// The signature timestamp is tied to YouTube's player build, which rotates every few
/// days; an hour-level TTL keeps at most one script download per session.
const STS_TTL: Duration = Duration::from_secs(6 * 3600);
/// After a failed resolution, wait before downloading the player script again.
const STS_FAIL_COOLDOWN: Duration = Duration::from_secs(10 * 60);
const MAX_IFRAME_API_BYTES: usize = 64 * 1024;
const MAX_PLAYER_SCRIPT_BYTES: usize = 8 * 1024 * 1024;

/// Cached player `signatureTimestamp` for WEB-client `player` requests.
#[derive(Default)]
pub(crate) struct SignatureTimestampCache {
    value: Option<(u32, Instant)>,
    failed_at: Option<Instant>,
}

/// Extracts the current player build id (8 hex chars) from the `iframe_api`
/// bootstrap script, which embeds the build path either plain or JS-escaped,
/// e.g. `.../s\/player\/e03ac44d\/www-widgetapi.vflset\/...`.
pub(crate) fn extract_player_id(iframe_js: &str) -> Option<String> {
    for marker in ["s/player/", "s\\/player\\/"] {
        let mut from = 0usize;
        while let Some(rel) = iframe_js[from..].find(marker) {
            let at = from + rel + marker.len();
            from = at;
            if let Some(id) = iframe_js.get(at..at + 8)
                && id.bytes().all(|b| b.is_ascii_hexdigit())
                && iframe_js
                    .get(at + 8..at + 9)
                    .is_some_and(|sep| sep == "/" || sep == "\\")
            {
                return Some(id.to_owned());
            }
        }
    }
    None
}

/// Reads the player build's `signatureTimestamp:NNNNN` (or short `sts:NNNNN`)
/// literal out of the player script.
pub(crate) fn extract_signature_timestamp(player_js: &str) -> Option<u32> {
    fn first_digits(tail: &str) -> &str {
        let end = tail
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(tail.len());
        &tail[..end]
    }
    let scan = |key: &str, exact: bool| -> Option<u32> {
        let mut from = 0usize;
        while let Some(rel) = player_js[from..].find(key) {
            let at = from + rel + key.len();
            from = at;
            let tail = player_js[at..].trim_start().strip_prefix(':')?.trim_start();
            let digits = first_digits(tail);
            let len_ok = if exact {
                digits.len() == 5
            } else {
                (4..=6).contains(&digits.len())
            };
            if len_ok && let Ok(value) = digits.parse() {
                return Some(value);
            }
        }
        None
    };
    scan("signatureTimestamp", false).or_else(|| scan("sts", true))
}

/// Generates the client playback nonce for one playback: 16 characters from the
/// web player's 64-char alphabet, unique per playback session.
pub(crate) fn playback_nonce(video_id: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let digest = Sha1::digest(format!("cpn:{video_id}:{nanos}:{seq}").as_bytes());
    let mut nonce = String::with_capacity(16);
    for byte in digest.iter().take(16) {
        nonce.push(ALPHABET[(byte >> 2) as usize] as char);
    }
    nonce
}

fn is_local_test_url(url: &str) -> bool {
    // Test-only escape hatch for the loopback mock servers, mirroring the documented
    // StreamRegistry precedent: release builds only accept trusted HTTPS YouTube URLs.
    cfg!(test) && url.starts_with("http://127.0.0.1:")
}

async fn read_bounded_text(
    resp: reqwest::Response,
    label: &str,
    max_bytes: usize,
) -> Result<String, AppError> {
    let bytes = read_bounded_bytes(resp, label, max_bytes).await?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl InnerTubeSession {
    /// Fetches the videostats playback URL for a signed-in watch of `video_id` via a
    /// WEB-client `player` request. The WEB client needs the current player's
    /// `signatureTimestamp`, or YouTube answers UNPLAYABLE and omits `playbackTracking`,
    /// so the timestamp is resolved first (cached; one small bootstrap plus one player
    /// script download per rotation).
    pub async fn fetch_watch_playback_stats_url(&self, video_id: &str) -> Result<String, AppError> {
        if self.account().is_none() {
            return Err(AppError::Auth(
                "Sign in with a Google account first to sync watch history.".into(),
            ));
        }
        if !is_video_id(video_id) {
            return Err(AppError::Parse(
                "invalid video ID for watch-history sync".into(),
            ));
        }
        let sts = self.resolve_signature_timestamp().await;
        let mut body = json!({
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true,
        });
        if let Some(sts) = sts {
            body["playbackContext"] = json!({
                "contentPlaybackContext": {
                    "html5Preference": "HTML5_PREF_WANTS",
                    "signatureTimestamp": sts,
                }
            });
        }
        let resp = self.post_web_account("player", body).await?;
        let playability = resp["playabilityStatus"]["status"]
            .as_str()
            .unwrap_or("UNKNOWN");
        let raw = resp
            .pointer("/playbackTracking/videostatsPlaybackUrl/baseUrl")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty());
        let url = match raw {
            None => {
                return Err(AppError::Parse(format!(
                    "videostats playback URL missing (playability {playability})"
                )));
            }
            Some(url) if !is_trusted_youtube_https_url(url) && !is_local_test_url(url) => {
                return Err(AppError::Parse(
                    "videostats playback URL rejected (untrusted origin)".into(),
                ));
            }
            Some(url) => url,
        };
        Ok(url.to_owned())
    }

    /// Reports the start of a genuine playback to the account's watch history with a
    /// single credentialed GET to the videostats playback URL (`ver=2`, `c=WEB`, `cpn`),
    /// the way the web player's stats beacon does.
    pub async fn report_watch_playback_started(
        &self,
        stats_url: &str,
        cpn: &str,
    ) -> Result<(), AppError> {
        let (req_epoch, signed_in, _) = self.snapshot_request_auth();
        let Some(session) = signed_in else {
            return Err(AppError::Auth(
                "Sign in with a Google account first to sync watch history.".into(),
            ));
        };
        if !is_trusted_youtube_https_url(stats_url) && !is_local_test_url(stats_url) {
            return Err(AppError::Parse(
                "videostats playback URL rejected (untrusted origin)".into(),
            ));
        }
        if cpn.len() != 16
            || !cpn
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(AppError::Parse("invalid playback nonce".into()));
        }
        let mut url = reqwest::Url::parse(stats_url)
            .map_err(|e| AppError::Parse(format!("invalid videostats URL: {e}")))?;
        url.query_pairs_mut()
            .append_pair("ver", "2")
            .append_pair("c", "WEB")
            .append_pair("cpn", cpn);
        let req = self
            .api_http
            .get(url)
            .header("User-Agent", WEB_UA)
            .header("Origin", self.base_url())
            .header("Referer", format!("{}/", self.base_url()))
            .timeout(TIMEOUT);
        let req = session.sign(req, YOUTUBE).map_err(AppError::Auth)?;
        let resp = req
            .send()
            .await
            .map_err(|e| AppError::from_reqwest("videostats playback", e))?
            .error_for_status()
            .map_err(|e| AppError::from_reqwest("videostats playback", e))?;
        self.persist_rotated_cookies(req_epoch, &session, &resp);
        if self.epoch() != req_epoch {
            return Err(AppError::Cancelled);
        }
        Ok(())
    }

    /// Resolves the current player's `signatureTimestamp`, caching successful values
    /// and rate-limiting repeated failures. The lock is held across the fetch so
    /// concurrent callers share one download instead of racing.
    async fn resolve_signature_timestamp(&self) -> Option<u32> {
        let mut cache = self.signature_timestamp.lock().await;
        if let Some((value, at)) = cache.value
            && at.elapsed() < STS_TTL
        {
            return Some(value);
        }
        if let Some(failed_at) = cache.failed_at
            && failed_at.elapsed() < STS_FAIL_COOLDOWN
        {
            return None;
        }
        match fetch_signature_timestamp(self.base_url(), &self.http).await {
            Some(sts) => {
                cache.value = Some((sts, Instant::now()));
                cache.failed_at = None;
                Some(sts)
            }
            None => {
                cache.failed_at = Some(Instant::now());
                None
            }
        }
    }
}

/// Downloads the widget bootstrap and the current player script and reads the
/// build's `signatureTimestamp` out of it.
async fn fetch_signature_timestamp(base_url: &str, http: &Client) -> Option<u32> {
    let iframe = read_bounded_text(
        http.get(format!("{base_url}/iframe_api"))
            .header("User-Agent", WEB_UA)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .ok()?,
        "iframe_api",
        MAX_IFRAME_API_BYTES,
    )
    .await
    .ok()?;
    let player_id = extract_player_id(&iframe)?;
    let script = read_bounded_text(
        http.get(format!(
            "{base_url}/s/player/{player_id}/player_ias.vflset/en_US/base.js"
        ))
        .header("User-Agent", WEB_UA)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .ok()?,
        "player script",
        MAX_PLAYER_SCRIPT_BYTES,
    )
    .await
    .ok()?;
    extract_signature_timestamp(&script)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    use super::*;
    use crate::auth::Session;

    /// Records full requests (method, path-with-query, headers) served by a mock
    /// YouTube origin and replies with canned responses per path prefix.
    struct MockYouTube {
        addr: std::net::SocketAddr,
    }

    impl MockYouTube {
        /// Serves `iframe_api`, the player script, `youtubei/v1/player`, and the
        /// videostats ping. `player_status` selects the playability shape returned by
        /// the player endpoint; `delay_player_ms` stalls the player response.
        fn spawn(player_status: &'static str, delay_player_ms: u64) -> (Self, Arc<AtomicUsize>) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let hits = Arc::new(AtomicUsize::new(0));
            let hits_srv = Arc::clone(&hits);
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { break };
                    let hits_c = Arc::clone(&hits_srv);
                    std::thread::spawn(move || {
                        for _ in 0..4 {
                            let mut buf = [0u8; 16384];
                            let Ok(n) = stream.read(&mut buf) else { return };
                            if n == 0 {
                                return;
                            }
                            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                            let first_line = req.lines().next().unwrap_or_default().to_owned();
                            hits_c.fetch_add(1, Ordering::SeqCst);
                            let path = first_line
                                .split_whitespace()
                                .nth(1)
                                .unwrap_or("/")
                                .to_owned();
                            let is_head_post = req.starts_with("POST");
                            if path.starts_with("/iframe_api") {
                                write_response(
                                    &mut stream,
                                    b"200 OK",
                                    "var scriptUrl = 'https:\\/\\/www.youtube.com\\/s\\/player\\/e03ac44d\\/www-widgetapi.vflset\\/www-widgetapi.js';",
                                    &[],
                                );
                            } else if path.starts_with("/s/player/") {
                                write_response(
                                    &mut stream,
                                    b"200 OK",
                                    "var a=1;signatureTimestamp:20802;var b=2;sts:999;",
                                    &[],
                                );
                            } else if path.starts_with("/youtubei/v1/player") {
                                if is_head_post && delay_player_ms > 0 {
                                    std::thread::sleep(std::time::Duration::from_millis(
                                        delay_player_ms,
                                    ));
                                }
                                // Echo the requested video back as the stats docid, like
                                // the real endpoint does.
                                let parts: Vec<&str> = req.split('"').collect();
                                let docid = parts
                                    .windows(3)
                                    .find(|w| w[0] == "videoId" && w[1].starts_with(':'))
                                    .map(|w| w[2])
                                    .unwrap_or("aqz-KE-bpKQ")
                                    .to_owned();
                                let body = if player_status == "OK" {
                                    json!({
                                        "playabilityStatus": {"status": "OK"},
                                        "playbackTracking": {
                                            "videostatsPlaybackUrl": {
                                                "baseUrl": format!("http://{addr}/api/stats/playback?cl=TEST&docid={docid}&el=detailpage")
                                            },
                                            "videostatsWatchtimeUrl": {"baseUrl": "ignored"}
                                        }
                                    })
                                } else {
                                    json!({
                                        "playabilityStatus": {
                                            "status": player_status,
                                            "reason": "Sign in to confirm you're not a bot"
                                        }
                                    })
                                };
                                let payload = serde_json::to_string(&body).unwrap();
                                let mut headers = vec!["Content-Type: application/json".to_owned()];
                                if is_head_post {
                                    headers.push(
                                        "Set-Cookie: SIDCC=rotated_ping; Path=/; Domain=.youtube.com"
                                            .to_owned(),
                                    );
                                }
                                write_response(&mut stream, b"200 OK", &payload, &headers);
                            } else if path.starts_with("/api/stats/playback") {
                                let lower = req.to_ascii_lowercase();
                                if !first_line.contains("ver=2")
                                    || !first_line.contains("c=WEB")
                                    || !first_line.contains("cpn=")
                                    || !lower.contains("cookie: sapisid=s1")
                                {
                                    write_response(
                                        &mut stream,
                                        b"400 Bad Request",
                                        "bad ping",
                                        &[],
                                    );
                                    continue;
                                }
                                write_response(&mut stream, b"204 No Content", "", &[]);
                            } else {
                                write_response(&mut stream, b"404 Not Found", "nope", &[]);
                            }
                        }
                    });
                }
            });
            (Self { addr }, hits)
        }

        fn base_url(&self) -> String {
            format!("http://{}", self.addr)
        }
    }

    fn write_response(
        stream: &mut std::net::TcpStream,
        status: &[u8],
        body: &str,
        headers: &[String],
    ) {
        let mut resp = format!(
            "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n",
            String::from_utf8_lossy(status),
            body.len()
        );
        for h in headers {
            resp.push_str(h);
            resp.push_str("\r\n");
        }
        resp.push_str("\r\n");
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.write_all(body.as_bytes());
    }

    fn signed_in_api(base_url: String) -> Arc<InnerTubeSession> {
        let session = Session::new("SAPISID=s1; SIDCC=orig".into(), Some("@alice".into()));
        let api = Arc::new(InnerTubeSession::with_base_url(base_url, Some(session)));
        // Stale vault epoch 0 so cookie rotations never touch the host credential store.
        let account = api.account();
        let _ = api.set_account_with_vault_epoch(account, 0);
        api
    }

    async fn read_request(stream: &mut TcpStream) -> String {
        let mut buf = vec![0u8; 16384];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    #[test]
    fn extracts_player_id_from_plain_and_escaped_bootstrap_text() {
        let escaped = "var scriptUrl = 'https:\\/\\/www.youtube.com\\/s\\/player\\/e03ac44d\\/www-widgetapi.vflset\\/www-widgetapi.js';";
        assert_eq!(extract_player_id(escaped).as_deref(), Some("e03ac44d"));
        let plain =
            "fetch('https://www.youtube.com/s/player/1a2b3c4d/player_ias.vflset/en_US/base.js')";
        assert_eq!(extract_player_id(plain).as_deref(), Some("1a2b3c4d"));
        assert_eq!(extract_player_id("no player build here"), None);
        // Not a build id: wrong alphabet / length.
        assert_eq!(
            extract_player_id("https://www.youtube.com/s/player/zzzzzzzzzz/other.js"),
            None
        );
    }

    #[test]
    fn extracts_signature_timestamp_literal_and_ignores_noise() {
        assert_eq!(
            extract_signature_timestamp("var a=1;signatureTimestamp:20802;var b=2;"),
            Some(20802)
        );
        assert_eq!(extract_signature_timestamp("sts:20412;"), Some(20412));
        assert_eq!(extract_signature_timestamp("nothing relevant"), None);
        // Short `sts` must match exactly five digits, not random JS numbers.
        assert_eq!(extract_signature_timestamp("sts:42;sts:12345"), Some(12345));
        // The full key wins over noise.
        assert_eq!(
            extract_signature_timestamp("a.signatureTimestamp: 19999 ,b:2"),
            Some(19999)
        );
    }

    #[test]
    fn playback_nonce_is_16_web_alphabet_chars_and_unique() {
        let a = playback_nonce("aqz-KE-bpKQ");
        let b = playback_nonce("aqz-KE-bpKQ");
        assert_eq!(a.len(), 16);
        assert_eq!(b.len(), 16);
        assert_ne!(a, b);
        for c in a.chars().chain(b.chars()) {
            assert!(c.is_ascii_alphanumeric() || c == '_' || c == '-');
        }
    }

    #[test]
    fn fetch_stats_url_posts_signed_in_player_with_sts_and_caches_it() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (mock, hits) = MockYouTube::spawn("OK", 0);
        let api = signed_in_api(mock.base_url());

        let url = rt
            .block_on(api.fetch_watch_playback_stats_url("aqz-KE-bpKQ"))
            .expect("stats url");
        assert!(url.starts_with(&mock.base_url()));
        assert!(url.contains("/api/stats/playback?"));
        // iframe_api + player script + player POST.
        assert!(hits.load(Ordering::SeqCst) >= 3);

        // The cached signature timestamp avoids a second bootstrap+script download.
        let before = hits.load(Ordering::SeqCst);
        let url2 = rt
            .block_on(api.fetch_watch_playback_stats_url("5C_HPTJg5ek"))
            .expect("second stats url");
        assert!(url2.contains("docid=5C_HPTJg5ek"));
        assert_eq!(hits.load(Ordering::SeqCst), before + 1);
    }

    #[test]
    fn fetch_stats_url_errors_honestly_when_tracking_is_missing() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (mock, _hits) = MockYouTube::spawn("LOGIN_REQUIRED", 0);
        let api = signed_in_api(mock.base_url());
        let err = rt
            .block_on(api.fetch_watch_playback_stats_url("aqz-KE-bpKQ"))
            .unwrap_err();
        assert!(matches!(err, AppError::Parse(_)));
        assert!(err.to_string().contains("LOGIN_REQUIRED"));
    }

    #[test]
    fn fetch_stats_url_requires_sign_in_and_valid_id() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let anon = InnerTubeSession::new(None);
        assert!(matches!(
            rt.block_on(anon.fetch_watch_playback_stats_url("aqz-KE-bpKQ")),
            Err(AppError::Auth(_))
        ));
        let (mock, _hits) = MockYouTube::spawn("OK", 0);
        let api = signed_in_api(mock.base_url());
        assert!(matches!(
            rt.block_on(api.fetch_watch_playback_stats_url("short")),
            Err(AppError::Parse(_))
        ));
    }

    #[test]
    fn fetch_stats_url_rejects_untrusted_playback_tracking_origin() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                std::thread::spawn(move || {
                    let mut buf = [0u8; 8192];
                    let _ = stream.read(&mut buf);
                    let body = r#"{"playabilityStatus":{"status":"OK"},"playbackTracking":{"videostatsPlaybackUrl":{"baseUrl":"https://evil.example.com/api/stats/playback?docid=x"}}}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.write_all(body.as_bytes());
                });
            }
        });
        let api = signed_in_api(format!("http://{addr}"));
        let err = rt
            .block_on(api.fetch_watch_playback_stats_url("aqz-KE-bpKQ"))
            .unwrap_err();
        assert!(matches!(err, AppError::Parse(_)));
        assert!(err.to_string().contains("untrusted origin"));
    }

    #[test]
    fn playback_ping_is_credentialed_and_rotates_cookies() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (addr, task, seen) = rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let seen = Arc::new(AtomicUsize::new(0));
            let seen_srv = Arc::clone(&seen);
            let task = tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.unwrap();
                let req = read_request(&mut sock).await;
                // HTTP/1.1 header names arrive lowercased from the client.
                let lower = req.to_ascii_lowercase();
                if lower.contains("cookie: sapisid=s1")
                    && lower.contains("authorization: sapisidhash ")
                {
                    seen_srv.fetch_add(1, Ordering::SeqCst);
                }
                let resp = "HTTP/1.1 204 No Content\r\nSet-Cookie: SIDCC=pinged; Path=/; Domain=.youtube.com\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = sock.write_all(resp.as_bytes()).await;
            });
            (addr, task, seen)
        });

        let api = signed_in_api(format!("http://{addr}"));
        let stats_url = format!("http://{addr}/api/stats/playback?cl=X&docid=aqz-KE-bpKQ");
        rt.block_on(api.report_watch_playback_started(&stats_url, "ABCDEFGHIJKLMNOP"))
            .expect("ping ok");
        rt.block_on(async {
            task.await.unwrap();
        });
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        assert_eq!(api.account().unwrap().get_cookie("SIDCC"), Some("pinged"));
    }

    #[test]
    fn playback_ping_reports_rejected_status_and_bad_nonce_honestly() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (addr, task) = rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let task = tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.unwrap();
                let _ = read_request(&mut sock).await;
                let resp =
                    "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = sock.write_all(resp.as_bytes()).await;
            });
            (addr, task)
        });

        let api = signed_in_api(format!("http://{addr}"));
        let stats_url = format!("http://{addr}/api/stats/playback?docid=aqz-KE-bpKQ");
        let outcome =
            rt.block_on(api.report_watch_playback_started(&stats_url, "ABCDEFGHIJKLMNOP"));
        assert!(
            matches!(outcome, Err(AppError::Auth(_))),
            "403 videostats must fail honestly as an auth rejection, got {outcome:?}"
        );
        rt.block_on(async {
            task.await.unwrap();
        });

        // A malformed nonce never leaves the client.
        assert!(matches!(
            rt.block_on(api.report_watch_playback_started(&stats_url, "short")),
            Err(AppError::Parse(_))
        ));
        // Non-YouTube HTTPS origins are always rejected, even in tests.
        assert!(matches!(
            rt.block_on(api.report_watch_playback_started(
                "https://notyoutube.com/api/stats/playback",
                "ABCDEFGHIJKLMNOP"
            )),
            Err(AppError::Parse(_))
        ));
    }
}
