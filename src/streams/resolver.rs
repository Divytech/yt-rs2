use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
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
pub use super::quality::available_heights;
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
static COOKIE_JAR_SEQ: AtomicU64 = AtomicU64::new(1);

/// RAII temporary Netscape cookie jar stored in the user's private `data_dir` with `0o600`
/// permissions (on Unix) and zeroed before removal on every exit path, including unwind/panic.
struct TempCookieJar {
    path: PathBuf,
    byte_len: usize,
}

impl TempCookieJar {
    fn create_in(dir: &Path, netscape_text: &str) -> std::io::Result<Self> {
        platform::create_private_dir(dir)?;
        cleanup_leftover_cookie_jars(dir);
        for _ in 0..8 {
            let seq = COOKIE_JAR_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!("yt-rs-cookies-{}-{seq}.txt", std::process::id()));
            match platform::create_private_file_excl(&path) {
                Ok(mut f) => {
                    let bytes = netscape_text.as_bytes();
                    if let Err(e) = f.write_all(bytes).and_then(|()| f.sync_all()) {
                        drop(f);
                        let _ = std::fs::remove_file(&path);
                        return Err(e);
                    }
                    return Ok(Self {
                        path,
                        byte_len: bytes.len(),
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

async fn fetch_player_client(
    http: &Client,
    client: PlayerClient,
    video_id: &str,
    visitor: &str,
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
    let mut req = http
        .post(format!(
            "{}/youtubei/v1/player?prettyPrint=false",
            client.endpoint()
        ))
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

async fn audio_reachable(http: &Client, client: PlayerClient, audio: &MediaFormat) -> bool {
    let range = if audio.content_length.is_some_and(|len| len > 1_500_000) {
        "bytes=1200000-1201023"
    } else {
        "bytes=0-1023"
    };
    let Ok(resp) = http
        .get(&audio.url)
        .header("User-Agent", client.ua())
        .header("Range", range)
        .timeout(Duration::from_secs(5))
        .send()
        .await
    else {
        return false;
    };
    resp.status().is_success()
}

pub async fn resolve_streams(
    api: &InnerTubeSession,
    video_id: &str,
    visitor: &str,
) -> Result<PlayerStreams, String> {
    if !is_video_id(video_id) {
        return Err("invalid YouTube video ID".to_owned());
    }
    let mut last_err = String::from("no player client succeeded");
    for client in [
        PlayerClient::VisionOs,
        PlayerClient::IosProducer,
        PlayerClient::Ios,
        PlayerClient::Android,
    ] {
        match fetch_player_client(&api.player_http, client, video_id, visitor).await {
            Ok(json) => match parse_player(video_id, &json) {
                Ok(mut streams) => {
                    // IOS/ANDROID adaptive audio is often capped/403 past 1 MiB without a PO token;
                    // skip fallback clients whose audio track fails a >1 MiB reachability check.
                    if matches!(client, PlayerClient::Ios | PlayerClient::Android)
                        && let Some(a) = pick_audio(&streams)
                        && !audio_reachable(&api.player_http, client, a).await
                    {
                        last_err = "fallback audio stream blocked (HTTP 403 past 1 MiB)".to_owned();
                        continue;
                    }
                    streams.playback_ua = client.ua().to_owned();
                    return Ok(streams);
                }
                Err(e) => last_err = e,
            },
            Err(e) => last_err = e,
        }
    }
    if let Ok(fallback) = yt_dlp_fallback(video_id, api.account()).await {
        return Ok(fallback);
    }
    Err(last_err)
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

pub async fn refresh_player_streams(
    api: &InnerTubeSession,
    video_id: &str,
) -> Result<PlayerStreams, AppError> {
    let start_epoch = api.epoch();
    let mut visitor = api.remember_visitor(&Value::Null);
    if visitor.is_empty() {
        let next_json = api.post_web("next", json!({"videoId": video_id})).await?;
        visitor = api.remember_visitor_for_epoch(start_epoch, &next_json);
    }
    if visitor.is_empty() {
        return Err(AppError::Parse(
            "missing visitorData during stream refresh".to_owned(),
        ));
    }
    let streams = resolve_streams(api, video_id, &visitor)
        .await
        .map_err(|e| AppError::classify_player(&e))?;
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

// ponytail: uses yt-dlp from PATH if present; embed QuickJS only if standalone signed-in web deciphering is needed.
async fn yt_dlp_fallback(
    video_id: &str,
    session: Option<Session>,
) -> Result<PlayerStreams, String> {
    if !is_video_id(video_id) {
        return Err("invalid video ID for fallback".to_owned());
    }
    let vid = video_id.to_owned();
    tokio::task::spawn_blocking(move || {
        let jar = match session {
            Some(s) => {
                let text = s.netscape_cookies_text();
                Some(
                    TempCookieJar::create_in(&platform::data_dir(), &text)
                        .map_err(|e| format!("cookie jar create failed: {e}"))?,
                )
            }
            None => None,
        };
        let mut cmd = Command::new("yt-dlp");
        cmd.args(["-J", "--no-playlist", "--no-warnings"]);
        if let Some(j) = &jar {
            cmd.arg("--cookies").arg(j.path());
        }
        cmd.arg(format!("https://www.youtube.com/watch?v={vid}"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        platform::configure_background_command(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("yt-dlp launch failed: {e}"))?;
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
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st),
                Ok(None) if start.elapsed() >= YTDLP_TIMEOUT => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err("yt-dlp timed out".to_owned());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!("yt-dlp wait failed: {e}"));
                }
            }
        }?;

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
            let jar = TempCookieJar::create_in(&dir, "SECRET_COOKIE_DATA").unwrap();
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
}
