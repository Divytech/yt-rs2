use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use reqwest::Client;
use serde_json::{Value, json};

use crate::api::{
    CONSENT, InnerTubeSession, MediaFormat, PlayerStreams, ResolvedPlayback, TIMEOUT, VISIONOS_UA,
    VideoCard, WEB_UA, WatchLoad, YOUTUBE, is_video_id, parse_cards, parse_player,
    parse_video_id_input, parse_watch, parse_yt_dlp_json,
};
use crate::auth::Session;
use crate::error::AppError;
use crate::platform;

#[cfg(test)]
pub use super::quality::available_tiers;
pub use super::quality::{pick_audio, pick_video};

const YOUTUBEI_GAPI: &str = "https://youtubei.googleapis.com";
const VISIONOS_VERSION: &str = "1.02";
const IOS_VERSION: &str = "20.10.4";
const IOS_UA: &str =
    "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)";
const IOS_PRODUCER_VERSION: &str = "0.147.945";
const IOS_PRODUCER_UA: &str =
    "com.google.ios.youtubeproducer/0.147.945 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)";
const ANDROID_VERSION: &str = "20.10.38";
const ANDROID_UA: &str = "com.google.android.youtube/20.10.38 (Linux; U; Android 14) gzip";

const YTDLP_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_YTDLP_STDOUT: u64 = 8 * 1024 * 1024;
const MAX_YTDLP_STDERR: u64 = 64 * 1024;
const HEDGE_DELAY: Duration = Duration::from_millis(900);
static COOKIE_JAR_SEQ: AtomicU64 = AtomicU64::new(1);

/// Returns current Unix timestamp in seconds if system clock is post-epoch.
pub(crate) fn now_unix_secs() -> Option<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// Extracts the `expire=<unix_secs>` parameter from a YouTube CDN or HLS manifest URL.
pub(crate) fn url_expires_at(url: &str) -> Option<u64> {
    if let Some((_, query)) = url.split_once('?') {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k == "expire"
                && let Ok(ts) = v.parse::<u64>()
                && ts > 0
            {
                return Some(ts);
            }
        }
    }
    if let Some((_, rest)) = url.split_once("/expire/")
        && let Some(seg) = rest.split('/').next()
        && let Ok(ts) = seg.parse::<u64>()
        && ts > 0
    {
        return Some(ts);
    }
    None
}

/// Returns true if `url` carries an `expire` timestamp already expired or within `margin_secs`.
pub(crate) fn url_is_expiring_soon(url: &str, now_secs: u64, margin_secs: u64) -> bool {
    url_expires_at(url).is_some_and(|exp| exp <= now_secs.saturating_add(margin_secs))
}

/// Returns true if any URL in a resolved `PlayerStreams` looks valid relative to `now_secs`
/// (i.e., the host clock is not already ahead of YouTube's issued `expire` timestamp).
pub(crate) fn stream_clock_looks_sane(streams: &PlayerStreams, now_secs: u64) -> bool {
    streams
        .videos
        .iter()
        .chain(streams.audios.iter())
        .map(|f| f.url.as_str())
        .chain(streams.hls_manifest_url.as_deref())
        .filter_map(url_expires_at)
        .any(|exp| exp > now_secs.saturating_add(60))
}

/// Returns true if any stream or manifest URL in `streams` is already expired or expiring soon.
pub(crate) fn streams_expiring_soon(
    streams: &PlayerStreams,
    now_secs: u64,
    margin_secs: u64,
) -> bool {
    streams
        .videos
        .iter()
        .chain(streams.audios.iter())
        .map(|f| f.url.as_str())
        .chain(streams.hls_manifest_url.as_deref())
        .any(|u| url_is_expiring_soon(u, now_secs, margin_secs))
}

/// RAII temporary Netscape cookie jar stored in the user's private `data_dir` with `0o600`
/// permissions (on Unix) and zeroed before removal on every exit path, including unwind/panic.
struct TempCookieJar {
    path: PathBuf,
    byte_len: usize,
}

impl TempCookieJar {
    fn create_in(dir: &Path, netscape_bytes: &[u8]) -> std::io::Result<Self> {
        platform::create_private_dir(dir)?;
        cleanup_leftover_cookie_jars(dir);
        for _ in 0..8 {
            let seq = COOKIE_JAR_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!("yt-rs-cookies-{}-{seq}.txt", std::process::id()));
            match platform::create_private_file_excl(&path) {
                Ok(mut f) => {
                    if let Err(e) = f.write_all(netscape_bytes).and_then(|()| f.sync_all()) {
                        drop(f);
                        let _ = std::fs::remove_file(&path);
                        return Err(e);
                    }
                    return Ok(Self {
                        path,
                        byte_len: netscape_bytes.len(),
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "exhausted unique cookie jar filenames",
        ))
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempCookieJar {
    fn drop(&mut self) {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(&self.path) {
            let zeros = vec![0u8; self.byte_len.min(64 * 1024)];
            let _ = f.write_all(&zeros);
            let _ = f.sync_all();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn cleanup_leftover_cookie_jars(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with("yt-rs-cookies-") && name_str.ends_with(".txt") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[derive(Clone, Copy)]
enum PlayerClient {
    VisionOs,
    IosProducer,
    Ios,
    Android,
}

impl PlayerClient {
    fn endpoint(self) -> &'static str {
        match self {
            Self::VisionOs | Self::IosProducer | Self::Ios => YOUTUBE,
            Self::Android => YOUTUBEI_GAPI,
        }
    }

    fn ua(self) -> &'static str {
        match self {
            Self::VisionOs => VISIONOS_UA,
            Self::IosProducer => IOS_PRODUCER_UA,
            Self::Ios => IOS_UA,
            Self::Android => ANDROID_UA,
        }
    }

    fn client_id(self) -> &'static str {
        match self {
            Self::VisionOs => "101",
            Self::IosProducer => "92",
            Self::Ios => "5",
            Self::Android => "3",
        }
    }

    fn version(self) -> &'static str {
        match self {
            Self::VisionOs => VISIONOS_VERSION,
            Self::IosProducer => IOS_PRODUCER_VERSION,
            Self::Ios => IOS_VERSION,
            Self::Android => ANDROID_VERSION,
        }
    }

    fn context(self, visitor_data: &str) -> Value {
        match self {
            Self::VisionOs => json!({
                "clientName": "VISIONOS",
                "clientVersion": VISIONOS_VERSION,
                "deviceMake": "Apple",
                "deviceModel": "RealityDevice17,1",
                "userAgent": VISIONOS_UA,
                "osName": "visionOS",
                "osVersion": "26.5.23O471",
                "hl": "en",
                "gl": "US",
                "visitorData": visitor_data,
            }),
            Self::IosProducer => json!({
                "clientName": "IOS_PRODUCER",
                "clientVersion": IOS_PRODUCER_VERSION,
                "deviceMake": "Apple",
                "deviceModel": "iPhone16,2",
                "osName": "iPhone",
                "osVersion": "18.3.2.22D82",
                "hl": "en",
                "gl": "US",
                "visitorData": visitor_data,
            }),
            Self::Ios => json!({
                "clientName": "IOS",
                "clientVersion": IOS_VERSION,
                "deviceMake": "Apple",
                "deviceModel": "iPhone16,2",
                "osName": "iPhone",
                "osVersion": "18.3.2.22D82",
                "hl": "en",
                "gl": "US",
                "visitorData": visitor_data,
            }),
            Self::Android => json!({
                "clientName": "ANDROID",
                "clientVersion": ANDROID_VERSION,
                "androidSdkVersion": 34,
                "osName": "Android",
                "osVersion": "14",
                "hl": "en",
                "gl": "US",
                "visitorData": visitor_data,
            }),
        }
    }
}

struct ClientAttemptErr {
    message: String,
    terminal: bool,
}

fn pick_preferred_client_err(a: ClientAttemptErr, b: ClientAttemptErr) -> ClientAttemptErr {
    if b.terminal && !a.terminal {
        return b;
    }
    if a.terminal && !b.terminal {
        return a;
    }
    let a_playability = a.message.starts_with("playabilityStatus ");
    let b_playability = b.message.starts_with("playabilityStatus ");
    if b_playability && !a_playability {
        return b;
    }
    a
}

fn is_terminal_playability_error(err: &str, signed_in: bool) -> bool {
    let Some(rest) = err.strip_prefix("playabilityStatus ERROR:") else {
        return false;
    };
    let lower = rest.to_ascii_lowercase();
    if signed_in && lower.contains("private") {
        return false;
    }
    lower.contains("unavailable")
        || lower.contains("removed")
        || lower.contains("deleted")
        || lower.contains("terminated")
        || lower.contains("not available")
        || lower.contains("private")
        || lower.contains("does not exist")
}

async fn fetch_player_client(
    http: &Client,
    client: PlayerClient,
    video_id: &str,
    visitor: &str,
    endpoint_override: Option<&str>,
) -> Result<Value, String> {
    if !is_video_id(video_id) {
        return Err("invalid YouTube video ID".to_owned());
    }
    let body = json!({
        "context": {"client": client.context(visitor)},
        "videoId": video_id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    let base = endpoint_override.unwrap_or_else(|| client.endpoint());
    let mut req = http
        .post(format!("{base}/youtubei/v1/player?prettyPrint=false"))
        .header("User-Agent", client.ua())
        .header("Origin", YOUTUBE)
        .header("Cookie", CONSENT)
        .header("X-YouTube-Client-Name", client.client_id())
        .header("X-YouTube-Client-Version", client.version())
        .timeout(Duration::from_secs(8))
        .json(&body);
    if !visitor.is_empty() {
        req = req.header("X-Goog-Visitor-Id", visitor);
    }
    req.send()
        .await
        .map_err(|e| format!("player request failed: {}", e.without_url()))?
        .error_for_status()
        .map_err(|e| format!("player HTTP error: {}", e.without_url()))?
        .json()
        .await
        .map_err(|e| format!("player JSON parse failed: {}", e.without_url()))
}

/// WIN-FP1-001: classified outcome of a single CDN reachability probe. A transport-level
/// failure (connection refused/reset or timeout during a CDN blackout) must stay
/// distinguishable from an HTTP-status rejection: a refused connection means the URLs are
/// fine but the CDN is transiently unreachable, so the player should keep its bounded
/// outage retry spacing, while an HTTP rejection (typically an expired URL's 403) means a
/// fast URL refresh is the right remedy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CdnProbe {
    Reachable,
    /// The CDN answered with a non-success HTTP status.
    Rejected,
    /// The connection could not be established at all (refused/reset/timed out).
    Unreachable,
}

async fn url_range_reachable(http: &Client, ua: &str, url: &str, range: Option<&str>) -> CdnProbe {
    let mut req = http
        .get(url)
        .header("User-Agent", ua)
        .timeout(Duration::from_secs(4));
    if let Some(r) = range {
        req = req.header("Range", r);
    }
    let Ok(resp) = req.send().await else {
        return CdnProbe::Unreachable;
    };
    if resp.status().is_success() {
        CdnProbe::Reachable
    } else {
        CdnProbe::Rejected
    }
}

/// Probe failure text used as the recovery reason. The transport variant deliberately
/// avoids the "403" marker so `try_schedule_recovery` applies its non-403 outage spacing
/// instead of the fast expired-URL retry cadence (WIN-FP1-001: the Windows transport test
/// confirmed no actual HTTP 403 occurred during the fast-refusal blackout, yet the old
/// single message carried the marker and collapsed the bounded budget mid-outage).
fn cdn_probe_failure_message(probe: CdnProbe) -> Option<&'static str> {
    match probe {
        CdnProbe::Reachable => None,
        CdnProbe::Rejected => {
            Some("resolved stream URL rejected on CDN probe (HTTP 403 / unreachable)")
        }
        CdnProbe::Unreachable => {
            Some("resolved stream URL unreachable on CDN probe (connection failed)")
        }
    }
}

async fn audio_probe(http: &Client, client: PlayerClient, audio: &MediaFormat) -> CdnProbe {
    let range = if audio.content_length.is_some_and(|len| len > 1_500_000) {
        "bytes=1200000-1201023"
    } else {
        "bytes=0-1023"
    };
    url_range_reachable(http, client.ua(), &audio.url, Some(range)).await
}

async fn audio_reachable(http: &Client, client: PlayerClient, audio: &MediaFormat) -> bool {
    matches!(audio_probe(http, client, audio).await, CdnProbe::Reachable)
}

async fn streams_reachable_for_recovery(
    http: &Client,
    client: PlayerClient,
    streams: &PlayerStreams,
) -> CdnProbe {
    let mut checked = false;
    if let Some(v) = pick_video(streams, 2160) {
        checked = true;
        match url_range_reachable(http, client.ua(), &v.url, Some("bytes=0-1023")).await {
            CdnProbe::Reachable => {}
            other => return other,
        }
    }
    if let Some(a) = pick_audio(streams) {
        checked = true;
        match audio_probe(http, client, a).await {
            CdnProbe::Reachable => {}
            other => return other,
        }
    }
    if !checked && let Some(hls) = streams.hls_manifest_url.as_deref() {
        return url_range_reachable(http, client.ua(), hls, None).await;
    }
    CdnProbe::Reachable
}

#[allow(clippy::too_many_arguments)]
async fn try_player_client(
    http: &Client,
    client: PlayerClient,
    video_id: &str,
    visitor: &str,
    signed_in: bool,
    verify_reachability: bool,
    endpoint_override: Option<&str>,
) -> Result<PlayerStreams, ClientAttemptErr> {
    let json = fetch_player_client(http, client, video_id, visitor, endpoint_override)
        .await
        .map_err(|message| ClientAttemptErr {
            message,
            terminal: false,
        })?;
    let mut streams = parse_player(video_id, &json).map_err(|message| {
        let terminal = is_terminal_playability_error(&message, signed_in);
        ClientAttemptErr { message, terminal }
    })?;
    if verify_reachability {
        let probe = streams_reachable_for_recovery(http, client, &streams).await;
        if let Some(message) = cdn_probe_failure_message(probe) {
            return Err(ClientAttemptErr {
                message: message.to_owned(),
                terminal: false,
            });
        }
    } else if matches!(client, PlayerClient::Ios | PlayerClient::Android)
        && let Some(a) = pick_audio(&streams)
        && !audio_reachable(http, client, a).await
    {
        // IOS/ANDROID adaptive audio is often capped/403 past 1 MiB without a PO token;
        // skip fallback clients whose audio track fails a >1 MiB reachability check.
        return Err(ClientAttemptErr {
            message: "fallback audio stream blocked (HTTP 403 past 1 MiB)".to_owned(),
            terminal: false,
        });
    }
    streams.playback_ua = client.ua().to_owned();
    Ok(streams)
}

#[allow(clippy::too_many_arguments)]
async fn resolve_hedged_pair(
    http: &Client,
    primary: PlayerClient,
    secondary: PlayerClient,
    video_id: &str,
    visitor: &str,
    signed_in: bool,
    verify_reachability: bool,
    hedge_delay: Duration,
    endpoint_override: Option<&str>,
) -> Result<PlayerStreams, ClientAttemptErr> {
    let first = try_player_client(
        http,
        primary,
        video_id,
        visitor,
        signed_in,
        verify_reachability,
        endpoint_override,
    );
    tokio::pin!(first);

    let first_err = tokio::select! {
        res = &mut first => match res {
            Ok(s) => return Ok(s),
            Err(e) if e.terminal => return Err(e),
            Err(e) => Some(e),
        },
        () = tokio::time::sleep(hedge_delay) => None,
    };

    if let Some(e1) = first_err {
        return try_player_client(
            http,
            secondary,
            video_id,
            visitor,
            signed_in,
            verify_reachability,
            endpoint_override,
        )
        .await
        .map_err(|e2| pick_preferred_client_err(e1, e2));
    }

    let second = try_player_client(
        http,
        secondary,
        video_id,
        visitor,
        signed_in,
        verify_reachability,
        endpoint_override,
    );
    tokio::pin!(second);

    tokio::select! {
        r1 = &mut first => match r1 {
            Ok(s) => Ok(s),
            Err(e1) if e1.terminal => Err(e1),
            Err(e1) => second.await.map_err(|e2| pick_preferred_client_err(e1, e2)),
        },
        r2 = &mut second => match r2 {
            // Prefer the primary client's full format set (e.g. VISIONOS with
            // 1440p/2160p/HDR/AV1/VP9/Opus) over a faster truncated fallback
            // (IOS_PRODUCER caps at 1080p H.264 SDR/AAC); return the warm
            // fallback only if the primary request fails.
            Ok(sec) => match first.await {
                Ok(pri) => Ok(pri),
                Err(_) => Ok(sec),
            },
            Err(e2) if e2.terminal => Err(e2),
            Err(e2) => first.await.map_err(|e1| pick_preferred_client_err(e1, e2)),
        },
    }
}

async fn resolve_player_clients(
    http: &Client,
    video_id: &str,
    visitor: &str,
    signed_in: bool,
    verify_reachability: bool,
    hedge_delay: Duration,
    endpoint_override: Option<&str>,
) -> Result<PlayerStreams, ClientAttemptErr> {
    match resolve_hedged_pair(
        http,
        PlayerClient::VisionOs,
        PlayerClient::IosProducer,
        video_id,
        visitor,
        signed_in,
        verify_reachability,
        hedge_delay,
        endpoint_override,
    )
    .await
    {
        Ok(s) => Ok(s),
        Err(e) if e.terminal => Err(e),
        Err(e1) => resolve_hedged_pair(
            http,
            PlayerClient::Ios,
            PlayerClient::Android,
            video_id,
            visitor,
            signed_in,
            verify_reachability,
            hedge_delay,
            endpoint_override,
        )
        .await
        .map_err(|e2| pick_preferred_client_err(e1, e2)),
    }
}

async fn resolve_streams_with_options(
    api: &InnerTubeSession,
    video_id: &str,
    visitor: &str,
    verify_reachability: bool,
) -> Result<PlayerStreams, String> {
    if !is_video_id(video_id) {
        return Err("invalid YouTube video ID".to_owned());
    }
    let account = api.account();
    let signed_in = account.is_some();
    let err = match resolve_player_clients(
        &api.player_http,
        video_id,
        visitor,
        signed_in,
        verify_reachability,
        HEDGE_DELAY,
        None,
    )
    .await
    {
        Ok(streams) => return Ok(streams),
        Err(e) if e.terminal => return Err(e.message),
        Err(e) => e.message,
    };
    if let Ok(fallback) = yt_dlp_fallback(video_id, account).await {
        return Ok(fallback);
    }
    Err(err)
}

pub async fn resolve_streams(
    api: &InnerTubeSession,
    video_id: &str,
    visitor: &str,
) -> Result<PlayerStreams, String> {
    resolve_streams_with_options(api, video_id, visitor, false).await
}

pub async fn fetch_watch(api: &InnerTubeSession, video_id: &str) -> Result<WatchLoad, AppError> {
    let start_epoch = api.epoch();
    let next_json = api.post_web("next", json!({"videoId": video_id})).await?;
    let visitor = api.remember_visitor_for_epoch(start_epoch, &next_json);
    if visitor.is_empty() {
        return Err(AppError::Parse(
            "missing visitorData from InnerTube /next".to_owned(),
        ));
    }
    let streams = resolve_streams(api, video_id, &visitor)
        .await
        .map_err(|e| AppError::classify_player(&e))?;
    if api.epoch() != start_epoch {
        return Err(AppError::Cancelled);
    }
    let mut details = parse_watch(&next_json);
    if details.title.is_empty() {
        details.title = streams.title.clone();
    }
    if details.channel.is_empty() {
        details.channel = streams.author.clone();
    }
    Ok(WatchLoad { streams, details })
}

/// Download manager backend: `fetch_watch` whose `/player` requests follow
/// the session's configured InnerTube base URL. In production the base is
/// the real YouTube host (identical behaviour to [`fetch_watch`]); local
/// test fixtures point it at a loopback server so download tests never
/// touch the real service.
pub async fn fetch_watch_with_player_base(
    api: &InnerTubeSession,
    video_id: &str,
) -> Result<WatchLoad, AppError> {
    if !is_video_id(video_id) {
        return Err(AppError::Parse("invalid YouTube video ID".to_owned()));
    }
    let start_epoch = api.epoch();
    let next_json = api.post_web("next", json!({"videoId": video_id})).await?;
    let visitor = api.remember_visitor_for_epoch(start_epoch, &next_json);
    if visitor.is_empty() {
        return Err(AppError::Parse(
            "missing visitorData from InnerTube /next".to_owned(),
        ));
    }
    let base = api.base_url().to_owned();
    let streams = match resolve_player_clients(
        &api.player_http,
        video_id,
        &visitor,
        api.account().is_some(),
        false,
        HEDGE_DELAY,
        Some(&base),
    )
    .await
    {
        Ok(streams) => streams,
        Err(e) => return Err(AppError::classify_player(&e.message)),
    };
    if api.epoch() != start_epoch {
        return Err(AppError::Cancelled);
    }
    let mut details = parse_watch(&next_json);
    if details.title.is_empty() {
        details.title = streams.title.clone();
    }
    if details.channel.is_empty() {
        details.channel = streams.author.clone();
    }
    Ok(WatchLoad { streams, details })
}

/// Download manager backend: URL-refresh resolution routed through the
/// session's configured InnerTube base (see
/// [`fetch_watch_with_player_base`]).
///
/// Deliberately does **not** CDN-probe the fresh URLs
/// (`verify_reachability = false`), mirroring the initial resolution the
/// tracks came from: the download engine validates every chunk itself
/// (and bounds re-resolves), while a probe here rejects the primary
/// client whenever *any* of its formats is briefly rate-limited — which
/// degrades the answer to a fallback client whose different itag set
/// loses the active representation (the D2A mid-transfer failure chain).
/// A probe also spends CDN requests under the very throttling that
/// caused the refresh.
pub async fn refresh_player_streams_from_base(
    api: &InnerTubeSession,
    video_id: &str,
) -> Result<PlayerStreams, AppError> {
    refresh_player_streams_with_endpoint(api, video_id, Some(api.base_url()), false).await
}

pub async fn refresh_player_streams(
    api: &InnerTubeSession,
    video_id: &str,
) -> Result<PlayerStreams, AppError> {
    refresh_player_streams_with_endpoint(api, video_id, None, true).await
}

async fn refresh_player_streams_with_endpoint(
    api: &InnerTubeSession,
    video_id: &str,
    player_endpoint_override: Option<&str>,
    verify_reachability: bool,
) -> Result<PlayerStreams, AppError> {
    let start_epoch = api.epoch();
    // Always refresh /next on stream recovery so stale visitorData does not loop HTTP 403s.
    let visitor = match api.post_web("next", json!({"videoId": video_id})).await {
        Ok(next_json) => api.remember_visitor_for_epoch(start_epoch, &next_json),
        Err(e) => {
            if api.epoch() != start_epoch {
                return Err(AppError::Cancelled);
            }
            let cached = api.remember_visitor_for_epoch(start_epoch, &Value::Null);
            if cached.is_empty() {
                return Err(e);
            }
            cached
        }
    };
    if api.epoch() != start_epoch {
        return Err(AppError::Cancelled);
    }
    if visitor.is_empty() {
        return Err(AppError::Parse(
            "missing visitorData during stream refresh".to_owned(),
        ));
    }
    let streams = if let Some(endpoint) = player_endpoint_override {
        resolve_player_clients(
            &api.player_http,
            video_id,
            &visitor,
            api.account().is_some(),
            verify_reachability,
            HEDGE_DELAY,
            Some(endpoint),
        )
        .await
        .map_err(|e| AppError::classify_player(&e.message))?
    } else {
        resolve_streams_with_options(api, video_id, &visitor, verify_reachability)
            .await
            .map_err(|e| AppError::classify_player(&e))?
    };
    if api.epoch() != start_epoch {
        return Err(AppError::Cancelled);
    }
    Ok(streams)
}

pub async fn resolve_query(
    api: &InnerTubeSession,
    input: &str,
) -> Result<ResolvedPlayback, String> {
    let trimmed = input.trim();
    let (video_id, visitor_data, search_hits): (String, String, Vec<VideoCard>) =
        if let Some(id) = parse_video_id_input(trimmed) {
            let next_json = api
                .post_web("next", json!({"videoId": &id}))
                .await
                .map_err(|e| e.to_string())?;
            let visitor = api.remember_visitor(&next_json);
            if visitor.is_empty() {
                return Err("missing visitorData from InnerTube /next".to_owned());
            }
            (id, visitor, Vec::new())
        } else {
            let search_json = api
                .post_web("search", json!({"query": trimmed}))
                .await
                .map_err(|e| e.to_string())?;
            let visitor = api.remember_visitor(&search_json);
            let hits = parse_cards(&search_json, 5);
            let first = hits
                .first()
                .ok_or_else(|| format!("no video hits for \"{trimmed}\""))?
                .id
                .clone();
            (first, visitor, hits)
        };
    let streams = resolve_streams(api, &video_id, &visitor_data).await?;
    Ok(ResolvedPlayback {
        streams,
        search_hits,
    })
}

fn read_capped(pipe: impl Read, limit: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = pipe.take(limit).read_to_end(&mut out);
    out
}

fn validate_trusted_ytdlp_candidate(
    candidate: &Path,
    exe_dir: Option<&Path>,
    cwd: Option<&Path>,
) -> Option<PathBuf> {
    if candidate.as_os_str().is_empty() || !candidate.is_absolute() {
        return None;
    }
    let canon = std::fs::canonicalize(candidate).ok()?;
    if !canon.is_file() {
        return None;
    }
    if cfg!(windows)
        && !canon
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return None;
    }
    let in_exe_dir = exe_dir.is_some_and(|e| canon.parent() == Some(e));
    if cwd.is_some_and(|c| canon.starts_with(c)) && !in_exe_dir {
        return None;
    }
    Some(canon)
}

fn resolve_trusted_ytdlp_path() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().and_then(|d| std::fs::canonicalize(d).ok()));
    let cwd = std::env::current_dir()
        .ok()
        .and_then(|d| std::fs::canonicalize(d).ok());

    if let Some(override_path) = std::env::var_os("YT_YTDLP_PATH")
        && !override_path.is_empty()
    {
        return validate_trusted_ytdlp_candidate(
            Path::new(&override_path),
            exe_dir.as_deref(),
            cwd.as_deref(),
        );
    }

    let bin_name = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    if let Some(ref dir) = exe_dir
        && let Some(found) = validate_trusted_ytdlp_candidate(
            &dir.join(bin_name),
            exe_dir.as_deref(),
            cwd.as_deref(),
        )
    {
        return Some(found);
    }
    #[cfg(unix)]
    for sys_path in ["/usr/bin/yt-dlp", "/usr/local/bin/yt-dlp"] {
        if let Some(found) = validate_trusted_ytdlp_candidate(
            Path::new(sys_path),
            exe_dir.as_deref(),
            cwd.as_deref(),
        ) {
            return Some(found);
        }
    }
    None
}

struct ChildKillGuard(Option<Child>);

impl Drop for ChildKillGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct AbortFlagGuard(Arc<AtomicBool>);

impl Drop for AbortFlagGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

// ponytail: uses an explicit trusted yt-dlp path (`YT_YTDLP_PATH`, exe-sibling, or Unix system bin) instead of ambient PATH; embed QuickJS only if standalone signed-in web deciphering is needed.
async fn yt_dlp_fallback(
    video_id: &str,
    session: Option<Session>,
) -> Result<PlayerStreams, String> {
    if !is_video_id(video_id) {
        return Err("invalid video ID for fallback".to_owned());
    }
    let Some(ytdlp_bin) = resolve_trusted_ytdlp_path() else {
        return Err("trusted yt-dlp binary not configured or found".to_owned());
    };
    let vid = video_id.to_owned();
    let aborted = Arc::new(AtomicBool::new(false));
    let _abort_guard = AbortFlagGuard(Arc::clone(&aborted));
    tokio::task::spawn_blocking(move || {
        let jar = match session {
            Some(s) => {
                let mut raw = s.netscape_cookies_text().into_bytes();
                let res = TempCookieJar::create_in(&platform::data_dir(), &raw)
                    .map_err(|e| format!("cookie jar create failed: {e}"));
                crate::auth::scrub_bytes(&mut raw);
                Some(res?)
            }
            None => None,
        };
        let mut cmd = Command::new(&ytdlp_bin);
        cmd.args(["-J", "--no-playlist", "--no-warnings"]);
        if let Some(j) = &jar {
            cmd.arg("--cookies").arg(j.path());
        }
        cmd.arg(format!("https://www.youtube.com/watch?v={vid}"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        platform::configure_background_command(&mut cmd);

        let mut child_guard = ChildKillGuard(Some(
            cmd.spawn()
                .map_err(|e| format!("yt-dlp launch failed: {e}"))?,
        ));
        let child = child_guard.0.as_mut().expect("child present");
        let out_handle = child
            .stdout
            .take()
            .map(|p| std::thread::spawn(move || read_capped(p, MAX_YTDLP_STDOUT)));
        let err_handle = child
            .stderr
            .take()
            .map(|p| std::thread::spawn(move || read_capped(p, MAX_YTDLP_STDERR)));

        let start = Instant::now();
        let status = loop {
            if aborted.load(Ordering::Acquire) {
                break Err("yt-dlp cancelled".to_owned());
            }
            match child.try_wait() {
                Ok(Some(st)) => {
                    child_guard.0.take();
                    break Ok(st);
                }
                Ok(None) if start.elapsed() >= YTDLP_TIMEOUT => {
                    break Err("yt-dlp timed out".to_owned());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => {
                    break Err(format!("yt-dlp wait failed: {e}"));
                }
            }
        }?;
        drop(child_guard);

        let stdout = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
        let _stderr = err_handle.and_then(|h| h.join().ok()).unwrap_or_default();

        if !status.success() {
            return Err(format!("yt-dlp exited with {status}"));
        }
        let json: Value =
            serde_json::from_slice(&stdout).map_err(|e| format!("yt-dlp JSON parse: {e}"))?;
        parse_yt_dlp_json(&vid, &json, WEB_UA)
    })
    .await
    .map_err(|e| format!("yt-dlp join failed: {e}"))?
}

pub async fn probe_bytes(
    http: &Client,
    label: &str,
    url: &str,
    user_agent: &str,
) -> Result<String, String> {
    let mut resp = http
        .get(url)
        .header("User-Agent", user_agent)
        .header("Range", "bytes=0-1023")
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("{label} probe failed: {}", e.without_url()))?;
    let status = resp.status();
    let mut bytes = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("{label} read failed: {}", e.without_url()))?
    {
        bytes.extend_from_slice(&chunk);
        if bytes.len() >= 4096 {
            break;
        }
    }
    if !status.is_success() || bytes.is_empty() {
        return Err(format!(
            "{label} probe returned HTTP {status} ({} bytes)",
            bytes.len()
        ));
    }
    Ok(format!(
        "{label}: HTTP {} ({} bytes received)",
        status.as_u16(),
        bytes.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_cookie_jar_scrubs_and_deletes_on_drop_and_unwind() {
        let dir = std::env::temp_dir().join(format!("yt-rs-jar-test-{}", std::process::id()));
        let jar_path = {
            let jar = TempCookieJar::create_in(&dir, b"SECRET_COOKIE_DATA").unwrap();
            let p = jar.path().to_path_buf();
            assert!(p.is_file());
            let _res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _moved = jar;
                panic!("simulated unwind");
            }));
            p
        };
        assert!(!jar_path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_rejects_invalid_video_id_before_yt_dlp_or_player() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let api = InnerTubeSession::new(None);
        let err = rt
            .block_on(resolve_streams(&api, "../evil&arg=1", "vis"))
            .unwrap_err();
        assert!(err.contains("invalid"));
    }

    #[test]
    fn detects_url_expiry_and_clock_sanity() {
        let valid = "https://rr1---sn.googlevideo.com/videoplayback?expire=2000000500&itag=251";
        let expired = "https://rr1---sn.googlevideo.com/videoplayback?expire=2000000020&itag=251";
        let hls_exp = "https://manifest.googlevideo.com/api/manifest/hls_variant/expire/2000000030/file/index.m3u8";
        assert_eq!(url_expires_at(valid), Some(2_000_000_500));
        assert_eq!(url_expires_at(hls_exp), Some(2_000_000_030));
        assert!(!url_is_expiring_soon(valid, 2_000_000_000, 60));
        assert!(url_is_expiring_soon(expired, 2_000_000_000, 60));
        assert!(url_is_expiring_soon(hls_exp, 2_000_000_000, 60));

        let streams = PlayerStreams {
            video_id: "vid12345678".into(),
            title: "t".into(),
            author: "a".into(),
            videos: vec![MediaFormat {
                itag: 399,
                is_video: true,
                codec: "av01".into(),
                width: 1920,
                height: 1080,
                quality_tier: 1080,
                fps: 60,
                bitrate: 1_000_000,
                content_length: Some(100),
                dynamic_range: crate::api::DynamicRange::Sdr,
                bit_depth: 8,
                audio_lang: None,
                audio_label: None,
                is_default_audio: false,
                url: valid.into(),
            }],
            audios: Vec::new(),
            hls_manifest_url: None,
            is_live: false,
            is_active_live: false,
            is_upcoming: false,
            is_live_dvr_enabled: false,
            playback_ua: VISIONOS_UA.into(),
            captions: Vec::new(),
            translation_languages: Vec::new(),
        };
        assert!(stream_clock_looks_sane(&streams, 2_000_000_000));
        assert!(!streams_expiring_soon(&streams, 2_000_000_000, 60));
        assert!(streams_expiring_soon(&streams, 2_000_000_460, 60));
    }

    #[test]
    fn recovery_refresh_skips_403_primary_client_and_falls_back_to_working_client() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (base_url, srv) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base = format!("http://{addr}");
            let base_srv = base.clone();
            let srv = tokio::spawn(async move {
                while let Ok((mut sock, _)) = listener.accept().await {
                    let base_srv = base_srv.clone();
                    tokio::spawn(async move {
                        let mut buf = [0u8; 8192];
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                        let line0 = req.lines().next().unwrap_or("");
                        let send_json = |val: Value| -> Vec<u8> {
                            let body = serde_json::to_vec(&val).unwrap();
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                body.len()
                            )
                            .into_bytes()
                            .into_iter()
                            .chain(body)
                            .collect()
                        };
                        let resp = if line0.contains("/youtubei/v1/next") {
                            send_json(json!({"responseContext": {"visitorData": "FRESH_VIS"}}))
                        } else if line0.contains("/youtubei/v1/player") {
                            let body_start = req.find("\r\n\r\n").map(|i| i + 4).unwrap_or(req.len());
                            let body = &req[body_start..];
                            let (v_path, a_path) = if body.contains("VISIONOS") {
                                ("/cdn/403_v", "/cdn/403_a")
                            } else {
                                ("/cdn/ok_v", "/cdn/ok_a")
                            };
                            send_json(json!({
                                "playabilityStatus": {"status": "OK"},
                                "videoDetails": {"title": "Recovered", "author": "Ch"},
                                "streamingData": {
                                    "adaptiveFormats": [
                                        {"itag": 399, "mimeType": "video/mp4; codecs=\"av01.0.08M.08\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 2_000_000, "contentLength": "2048", "url": format!("{base_srv}{v_path}")},
                                        {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 128_000, "contentLength": "2048", "url": format!("{base_srv}{a_path}")}
                                    ]
                                }
                            }))
                        } else if line0.contains("/cdn/403_") {
                            b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                        } else if line0.contains("/cdn/ok_") {
                            let payload = vec![0xAAu8; 1024];
                            let mut h = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-1023/2048\r\nContent-Length: 1024\r\nConnection: close\r\n\r\n".to_vec();
                            h.extend_from_slice(&payload);
                            h
                        } else {
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
                        };
                        let _ = sock.write_all(&resp).await;
                    });
                }
            });
            (base, srv)
        });

        let api = InnerTubeSession::with_base_url(base_url.clone(), None);
        let refreshed = rt
            .block_on(refresh_player_streams_with_endpoint(
                &api,
                "5C_HPTJg5ek",
                Some(&base_url),
                true,
            ))
            .unwrap();
        assert!(refreshed.videos[0].url.contains("/cdn/ok_v"));
        assert!(refreshed.audios[0].url.contains("/cdn/ok_a"));
        srv.abort();
    }

    #[test]
    fn resolve_player_clients_propagates_terminal_error_from_secondary_pair() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (base_url, srv) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base = format!("http://{addr}");
            let srv = tokio::spawn(async move {
                while let Ok((mut sock, _)) = listener.accept().await {
                    tokio::spawn(async move {
                        let mut buf = [0u8; 8192];
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                        let body_start = req.find("\r\n\r\n").map(|i| i + 4).unwrap_or(req.len());
                        let body = &req[body_start..];
                        let json = if body.contains("VISIONOS") || body.contains("IOS_PRODUCER") {
                            json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "Sign in"}})
                        } else {
                            json!({"playabilityStatus": {"status": "ERROR", "reason": "Video unavailable"}})
                        };
                        let bytes = serde_json::to_vec(&json).unwrap();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            bytes.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        let _ = sock.write_all(&bytes).await;
                    });
                }
            });
            (base, srv)
        });

        let client = crate::api::build_http_client();
        let err = rt
            .block_on(resolve_player_clients(
                &client,
                "5C_HPTJg5ek",
                "vis",
                false,
                false,
                Duration::from_millis(50),
                Some(&base_url),
            ))
            .err()
            .unwrap();
        assert!(err.terminal);
        assert!(err.message.contains("unavailable"));
        srv.abort();
    }

    #[test]
    fn trusted_ytdlp_policy_rejects_relative_and_arbitrary_cwd_binaries() {
        let base = std::env::temp_dir().join(format!("yt-rs-ytdlp-pol-{}", std::process::id()));
        let cwd_dir = base.join("cwd");
        let exe_dir = base.join("bin");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&cwd_dir).unwrap();
        std::fs::create_dir_all(&exe_dir).unwrap();

        let bin_name = if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        };
        let cwd_bin = cwd_dir.join(bin_name);
        let exe_bin = exe_dir.join(bin_name);
        std::fs::write(&cwd_bin, b"stub").unwrap();
        std::fs::write(&exe_bin, b"stub").unwrap();

        assert_eq!(
            validate_trusted_ytdlp_candidate(Path::new(bin_name), Some(&exe_dir), Some(&cwd_dir)),
            None
        );
        let cwd_canon = std::fs::canonicalize(&cwd_dir).unwrap();
        let exe_canon = std::fs::canonicalize(&exe_dir).unwrap();
        assert_eq!(
            validate_trusted_ytdlp_candidate(&cwd_bin, Some(&exe_canon), Some(&cwd_canon)),
            None
        );
        assert!(
            validate_trusted_ytdlp_candidate(&exe_bin, Some(&exe_canon), Some(&cwd_canon))
                .is_some()
        );
        if cfg!(windows) {
            let bad_ext = exe_dir.join("yt-dlp.cmd");
            std::fs::write(&bad_ext, b"@echo off").unwrap();
            assert_eq!(
                validate_trusted_ytdlp_candidate(&bad_ext, Some(&exe_canon), Some(&cwd_canon)),
                None
            );
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cdn_probe_separates_transport_refusal_from_http_rejection() {
        // WIN-FP1-001: the recovery refresh's CDN probe must classify a transport-level
        // connection refusal separately from an HTTP status rejection. The Windows
        // fast-refusal blackout produced "HTTP 403 / unreachable" with no actual 403 on
        // the wire, which collapsed the player's bounded outage retry budget.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let http = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("test client");

        // A loopback port with no listener is connection-refused: Unreachable.
        let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_port = dead.local_addr().unwrap().port();
        drop(dead);
        let refused_url = format!("http://127.0.0.1:{dead_port}/videoplayback");
        assert_eq!(
            rt.block_on(url_range_reachable(&http, WEB_UA, &refused_url, None)),
            CdnProbe::Unreachable
        );

        // A live server answering 403 is an HTTP rejection: fast URL-refresh semantics.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            use std::io::{Read, Write};
            if let Ok((mut sock, _)) = listener.accept() {
                let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf);
                let _ = sock.write_all(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                let _ = sock.flush();
            }
        });
        let rejected_url = format!("http://127.0.0.1:{port}/videoplayback");
        assert_eq!(
            rt.block_on(url_range_reachable(
                &http,
                WEB_UA,
                &rejected_url,
                Some("bytes=0-1023")
            )),
            CdnProbe::Rejected
        );
        server.join().unwrap();

        // Message mapping: the transport reason must not carry the "403" marker the
        // player uses to select the fast expired-URL retry cadence; genuine HTTP
        // rejections keep it.
        let transport = cdn_probe_failure_message(CdnProbe::Unreachable).unwrap();
        assert!(transport.contains("connection"));
        assert!(!transport.contains("403"));
        let rejected = cdn_probe_failure_message(CdnProbe::Rejected).unwrap();
        assert!(rejected.contains("403"));
        assert!(cdn_probe_failure_message(CdnProbe::Reachable).is_none());
    }

    #[test]
    fn hedged_pair_prefers_slower_primary_over_faster_truncated_secondary() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (base_url, srv) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base = format!("http://{addr}");
            let srv = tokio::spawn(async move {
                while let Ok((mut sock, _)) = listener.accept().await {
                    tokio::spawn(async move {
                        let mut buf = [0u8; 8192];
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                        let body_start = req.find("\r\n\r\n").map(|i| i + 4).unwrap_or(req.len());
                        let body = &req[body_start..];
                        let payload = if body.contains("VISIONOS") {
                            tokio::time::sleep(Duration::from_millis(220)).await;
                            json!({
                                "playabilityStatus": {"status": "OK"},
                                "videoDetails": {"title": "4K HDR", "author": "Ch"},
                                "streamingData": {
                                    "adaptiveFormats": [
                                        {"itag": 701, "mimeType": "video/mp4; codecs=\"av01.0.12M.10\"", "width": 3840, "height": 2160, "fps": 60, "bitrate": 20_000_000, "colorInfo": {"transferCharacteristics": "COLOR_TRANSFER_CHARACTERISTICS_SMPTEST2084"}, "url": "http://127.0.0.1/701"},
                                        {"itag": 700, "mimeType": "video/mp4; codecs=\"av01.0.12M.10\"", "width": 2560, "height": 1440, "fps": 60, "bitrate": 12_000_000, "colorInfo": {"transferCharacteristics": "COLOR_TRANSFER_CHARACTERISTICS_SMPTEST2084"}, "url": "http://127.0.0.1/700"},
                                        {"itag": 299, "mimeType": "video/mp4; codecs=\"avc1.64002A\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 5_000_000, "url": "http://127.0.0.1/299"},
                                        {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 140_000, "url": "http://127.0.0.1/251"}
                                    ]
                                }
                            })
                        } else {
                            json!({
                                "playabilityStatus": {"status": "OK"},
                                "videoDetails": {"title": "1080p Only", "author": "Ch"},
                                "streamingData": {
                                    "adaptiveFormats": [
                                        {"itag": 299, "mimeType": "video/mp4; codecs=\"avc1.64002A\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 5_000_000, "url": "http://127.0.0.1/299"},
                                        {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128_000, "url": "http://127.0.0.1/140"}
                                    ]
                                }
                            })
                        };
                        let bytes = serde_json::to_vec(&payload).unwrap();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            bytes.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        let _ = sock.write_all(&bytes).await;
                    });
                }
            });
            (base, srv)
        });

        let client = crate::api::build_http_client();
        let streams = rt
            .block_on(resolve_player_clients(
                &client,
                "LXb3EKWsInQ",
                "vis",
                false,
                false,
                Duration::from_millis(25),
                Some(&base_url),
            ))
            .ok()
            .unwrap();
        let heights = super::super::quality::available_tiers(&streams);
        assert_eq!(heights, vec![2160, 1440, 1080]);
        assert!(streams.videos.iter().any(|v| v.dynamic_range.is_hdr()));
        assert!(streams.audios.iter().any(|a| a.codec == "opus"));
        srv.abort();
    }

    #[test]
    fn hedged_pair_falls_back_to_fast_secondary_when_primary_errors() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let rt = tokio::runtime::Runtime::new().unwrap();
        let (base_url, srv) = rt.block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let base = format!("http://{addr}");
            let srv = tokio::spawn(async move {
                while let Ok((mut sock, _)) = listener.accept().await {
                    tokio::spawn(async move {
                        let mut buf = [0u8; 8192];
                        let n = sock.read(&mut buf).await.unwrap_or(0);
                        let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                        let body_start = req.find("\r\n\r\n").map(|i| i + 4).unwrap_or(req.len());
                        let body = &req[body_start..];
                        let payload = if body.contains("VISIONOS") {
                            tokio::time::sleep(Duration::from_millis(180)).await;
                            json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "Sign in"}})
                        } else {
                            json!({
                                "playabilityStatus": {"status": "OK"},
                                "videoDetails": {"title": "Fallback", "author": "Ch"},
                                "streamingData": {
                                    "adaptiveFormats": [
                                        {"itag": 299, "mimeType": "video/mp4; codecs=\"avc1.64002A\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 5_000_000, "url": "http://127.0.0.1/299"},
                                        {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128_000, "url": "http://127.0.0.1/140"}
                                    ]
                                }
                            })
                        };
                        let bytes = serde_json::to_vec(&payload).unwrap();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            bytes.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        let _ = sock.write_all(&bytes).await;
                    });
                }
            });
            (base, srv)
        });

        let client = crate::api::build_http_client();
        let streams = rt
            .block_on(resolve_player_clients(
                &client,
                "LXb3EKWsInQ",
                "vis",
                false,
                false,
                Duration::from_millis(25),
                Some(&base_url),
            ))
            .ok()
            .unwrap();
        assert_eq!(super::super::quality::available_tiers(&streams), vec![1080]);
        assert_eq!(streams.audios[0].codec, "mp4a");
        srv.abort();
    }
}
