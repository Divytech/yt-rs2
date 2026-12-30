//! Download manager: transfer engine.
//!
//! One tokio task per queued download item. Active transfers are bounded by
//! a shared semaphore (`MAX_ACTIVE_TRANSFERS`); each item downloads its
//! tracks in bounded Range chunks into hidden `.part` siblings and
//! finalizes them with an atomic rename. HTTP Range responses are validated
//! before a single byte is appended (`206` must carry a matching
//! `Content-Range`; a `200` is only accepted from offset 0), so incompatible
//! or corrupted server responses never contaminate a partial file.

use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::api::PlayerStreams;
use crate::streams::resolver::{
    fetch_watch_with_player_base, refresh_player_streams_from_base, url_expires_at,
    url_is_expiring_soon,
};

use super::merge;
use super::model::{
    DownloadDestination, DownloadEvent, DownloadFailureKind, DownloadKind, DownloadQualityChoice,
    DownloadStatus,
};
use super::paths;
use super::{EngineDeps, Entry};

/// Concurrent active transfers across all profiles.
pub(crate) const MAX_ACTIVE_TRANSFERS: usize = 2;
/// Range chunk requested per HTTP GET (bounded memory, prompt cancel).
pub(crate) const CHUNK_BYTES: u64 = 1024 * 1024;
/// Hard cap on transient failures per transfer before giving up.
const MAX_TRANSIENT_ATTEMPTS: u32 = 8;
/// Hard cap on 429/Retry-After waits per transfer.
const MAX_THROTTLE_WAITS: u32 = 5;
/// Re-resolve attempts (expired URL / 403) per item run.
const MAX_RERESOLVES: u32 = 4;
/// Header wait for a chunk response.
const HEADER_TIMEOUT: Duration = Duration::from_secs(20);
/// Per-read deadline while streaming a chunk body.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a resolved source URL must still live before use.
const URL_EXPIRY_MARGIN_SECS: u64 = 90;
/// Aggregate download ceiling (bytes per second) while local playback is
/// active, so a download never starves the player's HTTP budget.
const PLAYBACK_LIMIT_BPS: f64 = 4.0 * 1024.0 * 1024.0;
/// Pause/poll interval while queued for a transfer slot.
const QUEUE_POLL: Duration = Duration::from_millis(200);

/// Cooperative pause/cancel signal shared between the manager and the
/// running item task.
pub(crate) struct ControlSignal {
    pause: AtomicBool,
    cancel: AtomicBool,
    queue_wait: Notify,
}

impl ControlSignal {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            pause: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            queue_wait: Notify::new(),
        })
    }
    pub(crate) fn request_pause(&self) {
        self.pause.store(true, Ordering::Release);
        self.queue_wait.notify_waiters();
    }
    pub(crate) fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Release);
        self.queue_wait.notify_waiters();
    }
    /// Clear a settled run's flags before re-arming (retry / resume).
    /// Only called once the previous task has reached a terminal state.
    pub(crate) fn reset(&self) {
        self.pause.store(false, Ordering::Release);
        self.cancel.store(false, Ordering::Release);
        self.queue_wait.notify_waiters();
    }
    fn paused(&self) -> bool {
        self.pause.load(Ordering::Acquire)
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
}

/// Aggregate download rate limiter: while local playback is active the
/// engine yields between chunks so the player keeps its share of the link.
pub(crate) struct Pacer {
    playback_active: Arc<AtomicBool>,
}

impl Pacer {
    pub(crate) fn new(playback_active: Arc<AtomicBool>) -> Self {
        Self { playback_active }
    }
    async fn pace(&self, window_bytes: u64, window_start: Instant) {
        if !self.playback_active.load(Ordering::Relaxed) || window_bytes == 0 {
            return;
        }
        let target_secs = window_bytes as f64 / PLAYBACK_LIMIT_BPS;
        let elapsed = window_start.elapsed().as_secs_f64();
        if elapsed < target_secs {
            tokio::time::sleep(Duration::from_secs_f64(target_secs - elapsed)).await;
        }
    }
}

/// Honest per-track byte accounting for one item, shared with the UI thread.
pub(crate) struct ProgressShared {
    tracks: Mutex<HashMap<&'static str, u64>>,
    total: Mutex<Option<u64>>,
    speed_bps: Mutex<f64>,
    window: Mutex<(Instant, u64)>,
    notices: Mutex<Vec<String>>,
}

impl ProgressShared {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            tracks: Mutex::new(HashMap::new()),
            total: Mutex::new(None),
            speed_bps: Mutex::new(0.0),
            window: Mutex::new((Instant::now(), 0)),
            notices: Mutex::new(Vec::new()),
        })
    }

    /// Record `n` freshly written bytes for a track. Returns true when the
    /// UI should be woken (throttled inside).
    pub(crate) fn add_bytes(&self, tag: &'static str, n: u64) -> bool {
        let mut wake = false;
        {
            let mut tracks = self.tracks.lock().unwrap_or_else(|e| e.into_inner());
            let slot = tracks.entry(tag).or_insert(0);
            *slot = slot.saturating_add(n);
        }
        let now = Instant::now();
        let mut window = self.window.lock().unwrap_or_else(|e| e.into_inner());
        window.1 = window.1.saturating_add(n);
        if now.duration_since(window.0) >= Duration::from_millis(500) {
            let secs = now.duration_since(window.0).as_secs_f64().max(0.001);
            let inst = window.1 as f64 / secs;
            let mut speed = self.speed_bps.lock().unwrap_or_else(|e| e.into_inner());
            *speed = if *speed <= 0.0 {
                inst
            } else {
                *speed * 0.5 + inst * 0.5
            };
            *window = (now, 0);
            wake = true;
        }
        wake
    }

    /// Set the authoritative on-disk byte count for a track (resume,
    /// restart-from-zero, completion).
    pub(crate) fn set_track(&self, tag: &'static str, bytes: u64) {
        let mut tracks = self.tracks.lock().unwrap_or_else(|e| e.into_inner());
        tracks.insert(tag, bytes);
    }

    pub(crate) fn downloaded(&self) -> u64 {
        self.tracks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .sum()
    }

    pub(crate) fn total(&self) -> Option<u64> {
        *self.total.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn set_total(&self, total: Option<u64>) {
        let mut t = self.total.lock().unwrap_or_else(|e| e.into_inner());
        if *t != total {
            *t = total;
        }
    }

    // ponytail: Downloads-page contract (progress readout); used by tests.
    #[allow(dead_code)]
    pub(crate) fn speed_bps(&self) -> f64 {
        *self.speed_bps.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ponytail: Downloads-page contract (progress readout); used by tests.
    #[allow(dead_code)]
    pub(crate) fn eta_secs(&self) -> Option<f64> {
        let total = self.total()?;
        let speed = self.speed_bps();
        if speed <= 1.0 {
            return None;
        }
        let remaining = total.saturating_sub(self.downloaded());
        Some(remaining as f64 / speed)
    }

    /// Idle the transfer window (pause/finish) so stale speed does not
    /// linger in the UI.
    pub(crate) fn freeze(&self) {
        let mut speed = self.speed_bps.lock().unwrap_or_else(|e| e.into_inner());
        *speed = 0.0;
        let mut window = self.window.lock().unwrap_or_else(|e| e.into_inner());
        *window = (Instant::now(), 0);
    }

    pub(crate) fn note(&self, detail: String) {
        let mut n = self.notices.lock().unwrap_or_else(|e| e.into_inner());
        if n.len() < 32 {
            n.push(detail);
        }
    }

    pub(crate) fn take_notes(&self) -> Vec<String> {
        let mut n = self.notices.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *n)
    }
}

/// The tracks an item transfers, resolved from `PlayerStreams`.
#[derive(Debug, Clone)]
pub(crate) struct TrackSpec {
    pub tag: &'static str,
    pub itag: u64,
    pub codec: String,
    pub tier: u64,
    pub fps: u64,
    pub total_hint: Option<u64>,
    pub url: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedTracks {
    pub kind: DownloadKind,
    pub video: Option<TrackSpec>,
    pub audio: Option<TrackSpec>,
    pub ua: String,
}

impl ResolvedTracks {
    pub(crate) fn spec(&self, tag: &str) -> Option<&TrackSpec> {
        match tag {
            "video" => self.video.as_ref(),
            _ => self.audio.as_ref(),
        }
    }
    pub(crate) fn spec_mut(&mut self, tag: &str) -> Option<&mut TrackSpec> {
        match tag {
            "video" => self.video.as_mut(),
            _ => self.audio.as_mut(),
        }
    }
}

/// Match the requested quality against resolved formats. Stream availability
/// alone does not authorize a download — that decision was made when the
/// request was accepted; this only selects formats.
pub(crate) fn pick_tracks(
    streams: &PlayerStreams,
    choice: &DownloadQualityChoice,
) -> Result<ResolvedTracks, (DownloadFailureKind, String)> {
    let track = |f: &crate::api::MediaFormat, tag: &'static str| TrackSpec {
        tag,
        itag: f.itag,
        codec: f.codec.clone(),
        tier: f.quality_tier,
        fps: f.fps,
        total_hint: f.content_length,
        url: f.url.clone(),
    };
    let default_audio = streams
        .audios
        .iter()
        .find(|a| a.is_default_audio)
        .or_else(|| streams.audios.first());
    let ua = streams.playback_ua.clone();
    match choice {
        DownloadQualityChoice::AudioOnly { lang } => {
            let audio = match lang {
                Some(want) => streams
                    .audios
                    .iter()
                    .find(|a| a.audio_lang.as_deref() == Some(want.as_str())),
                None => default_audio,
            };
            let Some(audio) = audio else {
                return Err((
                    DownloadFailureKind::QualityUnavailable,
                    "the requested audio track is not available".to_owned(),
                ));
            };
            Ok(ResolvedTracks {
                kind: DownloadKind::AudioOnly,
                video: None,
                audio: Some(track(audio, "audio")),
                ua,
            })
        }
        DownloadQualityChoice::BestAvailable => {
            let Some(video) = streams.videos.first() else {
                return Err((
                    DownloadFailureKind::QualityUnavailable,
                    "no downloadable video format is available".to_owned(),
                ));
            };
            Ok(ResolvedTracks {
                kind: DownloadKind::Video,
                video: Some(track(video, "video")),
                audio: default_audio.map(|a| track(a, "audio")),
                ua,
            })
        }
        DownloadQualityChoice::Video { tier, fps } => {
            let video = match fps {
                Some(want) => streams
                    .videos
                    .iter()
                    .find(|v| v.quality_tier == *tier && v.fps == *want),
                None => streams.videos.iter().find(|v| v.quality_tier == *tier),
            };
            let Some(video) = video else {
                return Err((
                    DownloadFailureKind::QualityUnavailable,
                    format!("quality {tier}p is not available for download"),
                ));
            };
            Ok(ResolvedTracks {
                kind: DownloadKind::Video,
                video: Some(track(video, "video")),
                audio: default_audio.map(|a| track(a, "audio")),
                ua,
            })
        }
    }
}

/// Outcome of a single track transfer.
pub(crate) enum TransferOutcome {
    /// The track reached its authoritative end.
    Completed,
    /// Pause was requested; the partial file is a consistent prefix.
    Paused,
    /// Cancel was requested.
    Cancelled,
    /// The transfer URL expired or was rejected; re-resolve and continue.
    NeedsReResolve,
    Failed {
        kind: DownloadFailureKind,
        detail: String,
        retryable: bool,
    },
}

/// Parse a `Content-Range: bytes <start>-<end>/<total|*>` header. Returns
/// `(start, end, total)`. Mirrors the strictness of the playback path
/// (`streams::chunked::parse_content_range`) without sharing its private
/// implementation.
fn parse_content_range(header: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = header.strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let start: u64 = start.trim().parse().ok()?;
    let end: u64 = end.trim().parse().ok()?;
    let total = if total.trim() == "*" {
        None
    } else {
        Some(total.trim().parse().ok()?)
    };
    if start > end {
        return None;
    }
    if let Some(t) = total
        && end >= t
    {
        return None;
    }
    Some((start, end, total))
}

/// A validated single chunk response.
enum Validated {
    /// 206 with a matching `Content-Range`.
    Partial {
        body: reqwest::Response,
        total: Option<u64>,
    },
    /// 200 at offset 0 (full object; server ignores Range).
    Full {
        body: reqwest::Response,
        total: Option<u64>,
    },
    /// Range handling broken/incompatible for this partial.
    RangeBroken,
    /// 401/403 — URL token expired or access revoked.
    Forbidden,
    /// Throttled; caller should honour Retry-After.
    Throttled(Duration),
    /// Transient server/transport failure; retry with backoff.
    Transient,
    /// Definitive failure; no retry.
    Fatal(String),
}

async fn fetch_chunk(
    http: &reqwest::Client,
    ua: &str,
    url: &str,
    start: u64,
    end_inclusive: Option<u64>,
) -> Validated {
    let range = match end_inclusive {
        Some(e) => format!("bytes={start}-{e}"),
        None => format!("bytes={start}-"),
    };
    let resp = match http
        .get(url)
        .header("User-Agent", ua)
        .header("Range", range)
        .timeout(HEADER_TIMEOUT)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            if e.status() == Some(reqwest::StatusCode::NOT_FOUND) {
                return Validated::Fatal("the source no longer provides this file".to_owned());
            }
            return Validated::Transient;
        }
    };
    match resp.status().as_u16() {
        206 => {
            let content_range = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_range);
            match content_range {
                Some((cr_start, cr_end, cr_total)) => {
                    if cr_start != start || cr_end < cr_start {
                        return Validated::RangeBroken;
                    }
                    if let Some(cl) = resp.content_length()
                        && cr_end - cr_start + 1 != cl
                    {
                        return Validated::RangeBroken;
                    }
                    Validated::Partial {
                        body: resp,
                        total: cr_total,
                    }
                }
                None => Validated::RangeBroken,
            }
        }
        200 => {
            if start != 0 {
                // Server ignored the Range header; appending would corrupt
                // the partial file.
                return Validated::RangeBroken;
            }
            let total = resp.content_length();
            Validated::Full { body: resp, total }
        }
        416 => Validated::RangeBroken,
        401 | 403 => Validated::Forbidden,
        429 => {
            let wait = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or(1)
                .min(30);
            Validated::Throttled(Duration::from_secs(wait))
        }
        408 | 500..=599 => Validated::Transient,
        404 | 410 => Validated::Fatal("the source no longer provides this file".to_owned()),
        code => Validated::Fatal(format!("unexpected server response {code}")),
    }
}

/// Transfer one track into `partial`. Appends only validated range data;
/// reports honest progress through `progress`.
pub(crate) async fn transfer_track(
    deps: &EngineDeps,
    entry: &Arc<Entry>,
    track: &mut TrackSpec,
    ua: &str,
    partial: &std::path::Path,
    tag: &'static str,
    other_total_hint: Option<u64>,
) -> TransferOutcome {
    let mut restarts: u32 = 0;
    let mut transient: u32 = 0;
    let mut throttles: u32 = 0;
    let mut last_len: Option<u64> = None;
    loop {
        if control_cancelled(entry) {
            return TransferOutcome::Cancelled;
        }
        if control_paused(entry) {
            return TransferOutcome::Paused;
        }
        // Open (create) the partial file; its length is the truth.
        // Avoid `.append(true)` because on Windows `FILE_APPEND_DATA` without
        // `FILE_WRITE_DATA` causes `set_len(0)` to fail with ERROR_ACCESS_DENIED.
        let mut file = match std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(partial)
        {
            Ok(f) => f,
            Err(e) => return io_failed(e, true),
        };
        let mut len = match file.metadata() {
            Ok(m) => m.len(),
            Err(e) => return io_failed(e, true),
        };
        // A partial longer than the known total can never be valid.
        if let Some(total) = track.total_hint
            && len > total
        {
            if let Err(e) = file.set_len(0) {
                return io_failed(e, true);
            }
            len = 0;
            progress_set_track(entry, tag, 0);
            progress_note(
                entry,
                "discarded a partial file that exceeded the source size".to_owned(),
            );
        }
        if let Err(e) = std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(len)) {
            return io_failed(e, true);
        }
        progress_set_track(entry, tag, len);
        if let Some(total) = track.total_hint
            && len >= total
        {
            let _ = file.sync_all();
            return TransferOutcome::Completed;
        }

        // Refresh the transfer URL close to expiry.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if url_is_expiring_soon(&track.url, now, URL_EXPIRY_MARGIN_SECS) {
            return TransferOutcome::NeedsReResolve;
        }

        // A completed body that did not advance the file is counted as a
        // transient failure (defends against a server drip-feeding EOFs).
        if last_len == Some(len) {
            transient = transient.saturating_add(1);
        } else {
            transient = 0;
        }
        last_len = Some(len);

        let end_inclusive = track
            .total_hint
            .map(|total| (len + CHUNK_BYTES - 1).min(total.saturating_sub(1)));
        match fetch_chunk(&deps.http, ua, &track.url, len, end_inclusive).await {
            Validated::Partial { body, total } => {
                if total != track.total_hint {
                    // The server's Content-Range total is authoritative.
                    track.total_hint = total;
                    progress_set_total(entry, combined_total(track.total_hint, other_total_hint));
                }
                match stream_body(deps, entry, body, &mut file, len, tag).await {
                    BodyOutcome::Ended => continue,
                    BodyOutcome::WriteFailed(kind, detail) => {
                        return TransferOutcome::Failed {
                            kind,
                            detail,
                            retryable: true,
                        };
                    }
                    BodyOutcome::Cancelled => return TransferOutcome::Cancelled,
                    BodyOutcome::Paused => return TransferOutcome::Paused,
                }
            }
            Validated::Full { body, total } => {
                if len > 0 {
                    // Cannot append a full-body response to a partial.
                    if restarts == 0 {
                        restarts += 1;
                        if let Err(e) = file.set_len(0) {
                            return io_failed(e, true);
                        }
                        progress_set_track(entry, tag, 0);
                        progress_note(
                            entry,
                            "the source stopped honouring Range; restarted the download from zero"
                                .to_owned(),
                        );
                        continue;
                    }
                    return TransferOutcome::Failed {
                        kind: DownloadFailureKind::SourceUnavailable,
                        detail: "the source stopped honouring Range requests".to_owned(),
                        retryable: true,
                    };
                }
                track.total_hint = total;
                progress_set_total(entry, combined_total(track.total_hint, other_total_hint));
                match stream_body(deps, entry, body, &mut file, len, tag).await {
                    BodyOutcome::Ended => continue,
                    BodyOutcome::WriteFailed(kind, detail) => {
                        return TransferOutcome::Failed {
                            kind,
                            detail,
                            retryable: true,
                        };
                    }
                    BodyOutcome::Cancelled => return TransferOutcome::Cancelled,
                    BodyOutcome::Paused => return TransferOutcome::Paused,
                }
            }
            Validated::RangeBroken => {
                if let Some(total) = track.total_hint
                    && len >= total
                {
                    let _ = file.sync_all();
                    return TransferOutcome::Completed;
                }
                if restarts == 0 && len > 0 {
                    restarts += 1;
                    if let Err(e) = file.set_len(0) {
                        return io_failed(e, true);
                    }
                    progress_set_track(entry, tag, 0);
                    progress_note(
                        entry,
                        "the source returned an invalid Range response; restarted from zero"
                            .to_owned(),
                    );
                    continue;
                }
                return TransferOutcome::Failed {
                    kind: DownloadFailureKind::SourceUnavailable,
                    detail: "the source returned incompatible Range responses".to_owned(),
                    retryable: true,
                };
            }
            Validated::Forbidden => return TransferOutcome::NeedsReResolve,
            Validated::Throttled(wait) => {
                if throttles >= MAX_THROTTLE_WAITS {
                    return TransferOutcome::Failed {
                        kind: DownloadFailureKind::Network,
                        detail: "the source kept throttling the download".to_owned(),
                        retryable: true,
                    };
                }
                throttles += 1;
                if !sleep_cancellable(entry, wait).await {
                    return TransferOutcome::Cancelled;
                }
            }
            Validated::Transient => {
                if transient >= MAX_TRANSIENT_ATTEMPTS {
                    return TransferOutcome::Failed {
                        kind: DownloadFailureKind::Network,
                        detail: "repeated network interruptions".to_owned(),
                        retryable: true,
                    };
                }
                transient += 1;
                let backoff =
                    Duration::from_millis(400 * u64::from(transient)).min(Duration::from_secs(8));
                if !sleep_cancellable(entry, backoff).await {
                    return TransferOutcome::Cancelled;
                }
            }
            Validated::Fatal(detail) => {
                return TransferOutcome::Failed {
                    kind: DownloadFailureKind::SourceUnavailable,
                    detail,
                    retryable: false,
                };
            }
        }
    }
}

/// Recompute the honest item total (this track + the other track). The
/// total stays unknown (`None`) until both tracks know theirs.
fn combined_total(own: Option<u64>, other: Option<u64>) -> Option<u64> {
    match (own, other) {
        (Some(o), Some(t)) => Some(o.saturating_add(t)),
        _ => None,
    }
}

enum BodyOutcome {
    /// The body ended (cleanly or by transport break). The loop re-reads
    /// the file length and resumes from the next range — no byte is ever
    /// appended without validation.
    Ended,
    /// A local write failed (disk full, permissions, ...).
    WriteFailed(DownloadFailureKind, String),
    Cancelled,
    Paused,
}

async fn stream_body(
    deps: &EngineDeps,
    entry: &Arc<Entry>,
    mut body: reqwest::Response,
    file: &mut std::fs::File,
    start_len: u64,
    tag: &'static str,
) -> BodyOutcome {
    let mut window_bytes: u64 = 0;
    let mut window_start = Instant::now();
    let mut written = start_len;
    let mut wake_pending = false;
    loop {
        let chunk = match tokio::time::timeout(READ_TIMEOUT, body.chunk()).await {
            Ok(Ok(Some(c))) => c,
            Ok(Ok(None)) | Ok(Err(_)) | Err(_) => {
                // Clean EOF, transport break or read deadline: the bytes
                // written so far are a valid prefix; the next Range request
                // resumes from the actual file length.
                let _ = file.flush();
                let _ = file.sync_all();
                if wake_pending {
                    deps.persist_progress_checkpoint(entry);
                }
                return BodyOutcome::Ended;
            }
        };
        if chunk.is_empty() {
            continue;
        }
        // Cancellation checkpoint between bounded reads.
        if control_cancelled(entry) {
            let _ = file.flush();
            return BodyOutcome::Cancelled;
        }
        if control_paused(entry) {
            let _ = file.flush();
            return BodyOutcome::Paused;
        }
        if let Err(e) = file.write_all(&chunk) {
            let (kind, detail) = paths::classify_io_error(&e);
            return BodyOutcome::WriteFailed(kind_from_str(kind), detail);
        }
        written = written.saturating_add(chunk.len() as u64);
        progress_set_track(entry, tag, written);
        if entry.progress.add_bytes(tag, chunk.len() as u64) {
            // Throttled UI wakeups (speed/ETA/bytes need a repaint ~2 Hz).
            deps.wake_ui();
            wake_pending = true;
        }
        window_bytes = window_bytes.saturating_add(chunk.len() as u64);
        // Pace the aggregate rate while playback is active.
        if window_bytes >= 256 * 1024 {
            deps.pacer.pace(window_bytes, window_start).await;
            window_bytes = 0;
            window_start = Instant::now();
        }
    }
}

fn control_cancelled(entry: &Arc<Entry>) -> bool {
    entry.control.cancelled()
}

fn control_paused(entry: &Arc<Entry>) -> bool {
    entry.control.paused()
}

fn progress_set_track(entry: &Arc<Entry>, tag: &'static str, bytes: u64) {
    entry.progress.set_track(tag, bytes);
}

fn progress_set_total(entry: &Arc<Entry>, total: Option<u64>) {
    entry.progress.set_total(total);
}

fn progress_note(entry: &Arc<Entry>, detail: String) {
    entry.progress.note(detail);
}

fn kind_from_str(kind: &str) -> DownloadFailureKind {
    DownloadFailureKind::from_db_str(kind).unwrap_or(DownloadFailureKind::Internal)
}

fn io_failed(e: std::io::Error, retryable: bool) -> TransferOutcome {
    let (kind, detail) = paths::classify_io_error(&e);
    TransferOutcome::Failed {
        kind: kind_from_str(kind),
        detail,
        retryable,
    }
}

/// Cancellation-aware sleep. Returns false when cancelled.
async fn sleep_cancellable(entry: &Arc<Entry>, dur: Duration) -> bool {
    let step = Duration::from_millis(150);
    let mut left = dur;
    while left > Duration::ZERO {
        if entry.control.cancelled() {
            return false;
        }
        let nap = step.min(left);
        tokio::time::sleep(nap).await;
        left = left.saturating_sub(nap);
    }
    !entry.control.cancelled()
}

/// Resolve fresh stream metadata for a video (the same resolution path the
/// Watch page uses) and enforce the download authorization gate.
pub(crate) async fn resolve_for_download(
    api: &Arc<crate::api::InnerTubeSession>,
    video_id: &str,
) -> Result<PlayerStreams, (DownloadFailureKind, String)> {
    let load = fetch_watch_with_player_base(api, video_id)
        .await
        .map_err(|e| classify_resolve_error(&e))?;
    let streams = load.streams;
    if streams.is_active_live || streams.is_live {
        return Err((
            DownloadFailureKind::LiveStream,
            "live streams cannot be downloaded while they are live".to_owned(),
        ));
    }
    if streams.videos.is_empty() && streams.audios.is_empty() {
        return Err((
            DownloadFailureKind::SourceUnavailable,
            "the source did not provide any downloadable media formats".to_owned(),
        ));
    }
    Ok(streams)
}

fn classify_resolve_error(e: &crate::error::AppError) -> (DownloadFailureKind, String) {
    match e {
        crate::error::AppError::Unavailable(detail) => (
            DownloadFailureKind::SourceUnavailable,
            format!("the video is unavailable: {detail}"),
        ),
        crate::error::AppError::Auth(detail) => (
            DownloadFailureKind::SourceUnavailable,
            format!("the source refused access: {detail}"),
        ),
        crate::error::AppError::Cancelled => (
            DownloadFailureKind::Internal,
            "the request was cancelled by an identity switch".to_owned(),
        ),
        other => (
            DownloadFailureKind::Network,
            format!(
                "could not resolve stream metadata: {}",
                crate::error::sanitize_for_ui(&other.to_string())
            ),
        ),
    }
}

/// Re-resolve and remap the given itags to fresh URLs (expired tokens,
/// transient 403s). Same-itag matching keeps the requested quality.
pub(crate) async fn re_resolve_tracks(
    api: &Arc<crate::api::InnerTubeSession>,
    video_id: &str,
    current: &ResolvedTracks,
) -> Result<ResolvedTracks, (DownloadFailureKind, String)> {
    let streams = refresh_player_streams_from_base(api, video_id)
        .await
        .map_err(|e| classify_resolve_error(&e))?;
    let remap = |spec: &Option<TrackSpec>| -> Option<TrackSpec> {
        let spec = spec.as_ref()?;
        let formats = if spec.tag == "video" {
            &streams.videos
        } else {
            &streams.audios
        };
        formats
            .iter()
            .find(|f| f.itag == spec.itag)
            .map(|f| TrackSpec {
                tag: spec.tag,
                itag: f.itag,
                codec: f.codec.clone(),
                tier: f.quality_tier,
                fps: f.fps,
                total_hint: f.content_length,
                url: f.url.clone(),
            })
    };
    let video = remap(&current.video);
    let audio = remap(&current.audio);
    if current.video.is_some() && video.is_none() {
        return Err((
            DownloadFailureKind::QualityUnavailable,
            "the downloaded quality is no longer available upstream".to_owned(),
        ));
    }
    if current.audio.is_some() && audio.is_none() {
        return Err((
            DownloadFailureKind::QualityUnavailable,
            "the downloaded audio track is no longer available upstream".to_owned(),
        ));
    }
    Ok(ResolvedTracks {
        kind: current.kind,
        video,
        audio,
        ua: streams.playback_ua.clone(),
    })
}

/// Concrete file layout for an item. Deterministic given the request and
/// track codecs, so an application restart rebuilds it exactly.
pub(crate) struct FilePlan {
    pub video: Option<TrackFiles>,
    pub audio: Option<TrackFiles>,
    /// External merged export target, when a merge is possible.
    pub merged_out: Option<PathBuf>,
    pub dir: PathBuf,
}

pub(crate) struct TrackFiles {
    pub partial: PathBuf,
    pub final_path: PathBuf,
}

impl FilePlan {
    pub(crate) fn files(&self, tag: &str) -> Option<&TrackFiles> {
        match tag {
            "video" => self.video.as_ref(),
            _ => self.audio.as_ref(),
        }
    }
}

pub(crate) fn build_file_plan(
    entry: &Entry,
    tracks: &ResolvedTracks,
    downloads_dir: &std::path::Path,
) -> FilePlan {
    let stem = entry_stem(entry);
    let dir = match &entry.request.destination {
        DownloadDestination::Managed => {
            paths::profile_downloads_dir(downloads_dir, entry.profile_id)
        }
        DownloadDestination::External { directory, .. } => directory.clone(),
    };
    let track_files = |spec: &TrackSpec| {
        let ext = paths::extension_for_codec(&spec.codec);
        // Managed storage keeps finalized tracks visible (mpv plays the
        // pair through audio-files). External exports stay hidden until
        // the item finishes, so users never see half-imported "final"
        // files; the item runner renames them at completion.
        let final_name = match &entry.request.destination {
            DownloadDestination::Managed => format!("{stem}.{}.{}", spec.tag, ext),
            _ => format!(".{stem}.{}.{}", spec.tag, ext),
        };
        TrackFiles {
            partial: dir.join(format!(".{stem}.{}.{}.part", entry.id, spec.tag)),
            final_path: dir.join(final_name),
        }
    };
    let merged_out = match &entry.request.destination {
        DownloadDestination::External { .. }
            if tracks.video.is_some() && tracks.audio.is_some() =>
        {
            let (v, a) = (
                tracks.video.as_ref().unwrap(),
                tracks.audio.as_ref().unwrap(),
            );
            let ext = merge::merged_container_for(&v.codec, &a.codec).0;
            Some(dir.join(format!("{stem}.{ext}")))
        }
        _ => None,
    };
    FilePlan {
        video: tracks.video.as_ref().map(track_files),
        audio: tracks.audio.as_ref().map(track_files),
        merged_out,
        dir,
    }
}

fn entry_stem(entry: &Entry) -> String {
    match &entry.request.destination {
        DownloadDestination::Managed => format!(
            "{}.{}",
            paths::safe_filename(&entry.request.title),
            entry.request.video_id
        ),
        DownloadDestination::External { file_name, .. } => paths::safe_filename(file_name),
    }
}

/// Whether a URL's embedded expiry timestamp has passed.
pub(crate) fn url_expired(url: &str) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match url_expires_at(url) {
        Some(exp) => now >= exp,
        None => false,
    }
}

/// The per-item runner: resolve → transfer tracks → finalize (merge for
/// external exports when FFmpeg is available). Spawned by the manager.
pub(crate) async fn run_item(deps: Arc<EngineDeps>, entry: Arc<Entry>) {
    // Wait for an active-transfer slot; stay responsive to cancellation
    // while queued.
    let _permit = loop {
        if entry.control.cancelled() {
            finish_cancelled(&deps, &entry);
            return;
        }
        if entry.control.paused() {
            set_status(&deps, &entry, DownloadStatus::Paused);
            deps.persist_entry(&entry);
            return;
        }
        tokio::select! {
            permit = deps.semaphore.clone().acquire_owned() => {
                match permit {
                    Ok(p) => break p,
                    Err(_) => {
                        finish_failed(&deps, &entry, DownloadFailureKind::Internal,
                            "the download engine was shut down".to_owned(), false);
                        return;
                    }
                }
            }
            _ = tokio::time::sleep(QUEUE_POLL) => {}
        }
    };
    if entry.control.cancelled() {
        finish_cancelled(&deps, &entry);
        return;
    }

    // Phase 1: resolve (or reuse) fresh track URLs.
    let mut tracks = {
        let existing = entry
            .resolved
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        match existing {
            Some(t)
                if !t.video.as_ref().is_some_and(|v| url_expired(&v.url))
                    && !t.audio.as_ref().is_some_and(|a| url_expired(&a.url)) =>
            {
                t
            }
            _ => {
                set_status(&deps, &entry, DownloadStatus::Resolving);
                deps.persist_entry(&entry);
                match resolve_for_download(&deps.api, &entry.request.video_id).await {
                    Ok(streams) => match pick_tracks(&streams, &entry.request.quality) {
                        Ok(t) => {
                            *entry
                                .quality_label
                                .lock()
                                .unwrap_or_else(|e| e.into_inner()) = quality_label(&t);
                            t
                        }
                        Err((kind, detail)) => {
                            finish_failed(&deps, &entry, kind, detail, false);
                            return;
                        }
                    },
                    Err((kind, detail)) => {
                        let retryable = matches!(kind, DownloadFailureKind::Network);
                        finish_failed(&deps, &entry, kind, detail, retryable);
                        return;
                    }
                }
            }
        }
    };
    *entry.resolved.lock().unwrap_or_else(|e| e.into_inner()) = Some(tracks.clone());
    if entry.control.cancelled() {
        finish_cancelled(&deps, &entry);
        return;
    }
    if entry.control.paused() {
        set_status(&deps, &entry, DownloadStatus::Paused);
        deps.persist_entry(&entry);
        return;
    }
    set_item_total(&entry, &tracks);
    set_status(&deps, &entry, DownloadStatus::Running);
    deps.persist_entry(&entry);

    // Phase 2: transfer tracks sequentially (video, then audio). A
    // re-resolve swaps in fresh URLs and retries the same track.
    let mut plan = build_file_plan(&entry, &tracks, &deps.downloads_dir());
    if let Err((kind, detail)) = ensure_dir(&plan.dir) {
        finish_failed(&deps, &entry, kind, detail, true);
        return;
    }
    for tag in ["video", "audio"] {
        if tracks.spec(tag).is_none() {
            continue;
        }
        let mut re_resolves: u32 = 0;
        loop {
            if entry.control.cancelled() {
                finish_cancelled(&deps, &entry);
                return;
            }
            if entry.control.paused() {
                set_status(&deps, &entry, DownloadStatus::Paused);
                deps.persist_entry(&entry);
                return;
            }
            if tracks.spec(tag).is_none() {
                break;
            }
            // A finalized track from a previous run is not re-downloaded
            // (promotion to the final name only happens on completion).
            if plan.files(tag).is_some_and(|f| f.final_path.exists()) {
                break;
            }
            let Some(files) = plan.files(tag) else {
                break;
            };
            let other_total_hint = if tag == "video" {
                tracks.audio.as_ref().and_then(|s| s.total_hint)
            } else {
                tracks.video.as_ref().and_then(|s| s.total_hint)
            };
            let spec_tag = tracks.spec(tag).expect("checked above").tag;
            let ua = tracks.ua.clone();
            let spec = tracks.spec_mut(tag).expect("checked above");
            match transfer_track(
                &deps,
                &entry,
                spec,
                &ua,
                &files.partial,
                spec_tag,
                other_total_hint,
            )
            .await
            {
                TransferOutcome::Completed => break,
                TransferOutcome::NeedsReResolve => {
                    re_resolves += 1;
                    if re_resolves > MAX_RERESOLVES {
                        finish_failed(
                            &deps,
                            &entry,
                            DownloadFailureKind::Network,
                            "the download URL could not be refreshed".to_owned(),
                            true,
                        );
                        return;
                    }
                    match re_resolve_tracks(&deps.api, &entry.request.video_id, &tracks).await {
                        Ok(fresh) if fresh.spec(tag).is_some() => {
                            tracks = fresh;
                            *entry.resolved.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(tracks.clone());
                            plan = build_file_plan(&entry, &tracks, &deps.downloads_dir());
                            set_item_total(&entry, &tracks);
                        }
                        Ok(_) => {
                            finish_failed(
                                &deps,
                                &entry,
                                DownloadFailureKind::QualityUnavailable,
                                "the downloaded quality is no longer available upstream".to_owned(),
                                false,
                            );
                            return;
                        }
                        Err((kind, detail)) => {
                            let retryable = matches!(kind, DownloadFailureKind::Network);
                            finish_failed(&deps, &entry, kind, detail, retryable);
                            return;
                        }
                    }
                }
                TransferOutcome::Cancelled => {
                    finish_cancelled(&deps, &entry);
                    return;
                }
                TransferOutcome::Paused => {
                    set_status(&deps, &entry, DownloadStatus::Paused);
                    deps.persist_entry(&entry);
                    return;
                }
                TransferOutcome::Failed {
                    kind,
                    detail,
                    retryable,
                } => {
                    finish_failed(&deps, &entry, kind, detail, retryable);
                    return;
                }
            }
        }
        // Track complete: atomically promote the partial to its final name.
        if let Some(files) = plan.files(tag)
            && let Err((kind, detail)) = promote_partial(&files.partial, &files.final_path)
        {
            finish_failed(&deps, &entry, kind, detail, true);
            return;
        }
    }

    // Phase 3: finalize (merge for external exports when possible).
    match finalize_plan(&deps, &entry, &plan).await {
        Ok(paths) => {
            set_status(&deps, &entry, DownloadStatus::Completed);
            entry.progress.freeze();
            deps.persist_entry_with_paths(&entry, &paths);
            deps.push_event(DownloadEvent::Completed {
                id: entry.id,
                video_id: entry.request.video_id.clone(),
                paths,
            });
            deps.wake_ui();
        }
        Err((kind, detail, retryable)) => {
            finish_failed(&deps, &entry, kind, detail, retryable);
        }
    }
}

fn set_item_total(entry: &Arc<Entry>, tracks: &ResolvedTracks) {
    let total = match (&tracks.video, &tracks.audio) {
        (Some(v), Some(a)) => v.total_hint.zip(a.total_hint).map(|(x, y)| x + y),
        (Some(v), None) => v.total_hint,
        (None, Some(a)) => a.total_hint,
        (None, None) => None,
    };
    entry.progress.set_total(total);
}

fn quality_label(tracks: &ResolvedTracks) -> String {
    match (&tracks.video, &tracks.audio) {
        (Some(v), Some(_)) => format!("{}p{} ({})", v.tier, v.fps, v.codec),
        (Some(v), None) => format!("{}p{} ({})", v.tier, v.fps, v.codec),
        (None, Some(a)) => format!("audio ({})", a.codec),
        (None, None) => String::new(),
    }
}

/// Merge (or expose) the finalized tracks for an external destination; the
/// managed destination simply reports its track paths.
async fn finalize_plan(
    deps: &Arc<EngineDeps>,
    entry: &Entry,
    plan: &FilePlan,
) -> Result<Vec<PathBuf>, (DownloadFailureKind, String, bool)> {
    match &entry.request.destination {
        DownloadDestination::Managed => {
            let mut paths = Vec::new();
            if let Some(v) = &plan.video {
                paths.push(v.final_path.clone());
            }
            if let Some(a) = &plan.audio {
                paths.push(a.final_path.clone());
            }
            Ok(paths)
        }
        DownloadDestination::External { .. } => {
            match (&plan.video, &plan.audio, &plan.merged_out) {
                (Some(v), Some(a), Some(out)) => {
                    // Both tracks: try an FFmpeg stream-copy merge.
                    set_status(deps, entry, DownloadStatus::Merging);
                    deps.persist_entry(entry);
                    match merge::merge_tracks(&v.final_path, &a.final_path, out).await {
                        Ok(()) => {
                            // Merged export succeeded; the raw hidden tracks
                            // were only intermediates — remove them.
                            let _ = std::fs::remove_file(&v.final_path);
                            let _ = std::fs::remove_file(&a.final_path);
                            Ok(vec![out.clone()])
                        }
                        Err(reason) => {
                            // Honest fallback: expose separate visible
                            // tracks and record why merging was skipped.
                            let paths =
                                reveal_hidden(&[v.final_path.clone(), a.final_path.clone()])?;
                            *entry.merge_note.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(reason);
                            Ok(paths)
                        }
                    }
                }
                (Some(v), Some(a), None) => {
                    reveal_hidden(&[v.final_path.clone(), a.final_path.clone()])
                }
                _ => {
                    let single = plan
                        .video
                        .as_ref()
                        .or(plan.audio.as_ref())
                        .map(|t| t.final_path.clone())
                        .ok_or((
                            DownloadFailureKind::Internal,
                            "no tracks to finalize".to_owned(),
                            false,
                        ))?;
                    reveal_hidden(&[single])
                }
            }
        }
    }
}

/// Turn hidden raw exports into visible files (`.x.video.mp4` →
/// `x.video.mp4`).
fn reveal_hidden(hidden: &[PathBuf]) -> Result<Vec<PathBuf>, (DownloadFailureKind, String, bool)> {
    let mut out = Vec::new();
    for h in hidden {
        let name = h
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let stripped = name.strip_prefix('.').unwrap_or(&name).to_owned();
        let target = h
            .parent()
            .map(|p| p.join(&stripped))
            .unwrap_or_else(|| PathBuf::from(&stripped));
        std::fs::rename(h, &target).map_err(|e| {
            let (kind, detail) = paths::classify_io_error(&e);
            (kind_from_str(kind), detail, true)
        })?;
        out.push(target);
    }
    Ok(out)
}

fn ensure_dir(dir: &std::path::Path) -> Result<(), (DownloadFailureKind, String)> {
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|e| {
        let (kind, detail) = paths::classify_io_error(&e);
        (kind_from_str(kind), detail)
    })
}

fn promote_partial(
    partial: &std::path::Path,
    final_path: &std::path::Path,
) -> Result<(), (DownloadFailureKind, String)> {
    if final_path.exists() {
        // Already promoted (restart after partial completion).
        let _ = std::fs::remove_file(partial);
        return Ok(());
    }
    if let Some(parent) = final_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::rename(partial, final_path).map_err(|e| {
        let (kind, detail) = paths::classify_io_error(&e);
        (kind_from_str(kind), detail)
    })
}

fn set_status(deps: &Arc<EngineDeps>, entry: &Entry, status: DownloadStatus) {
    *entry.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
    deps.wake_ui();
}

fn finish_cancelled(deps: &Arc<EngineDeps>, entry: &Entry) {
    // Discard partials (cancel semantics: no half files left behind).
    let resolved = entry
        .resolved
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(tracks) = resolved {
        let plan = build_file_plan(entry, &tracks, &deps.downloads_dir());
        for tag in ["video", "audio"] {
            if let Some(files) = plan.files(tag) {
                let _ = std::fs::remove_file(&files.partial);
            }
        }
    }
    entry.progress.freeze();
    set_status(deps, entry, DownloadStatus::Cancelled);
    deps.persist_entry(entry);
    deps.push_event(DownloadEvent::Cancelled {
        id: entry.id,
        video_id: entry.request.video_id.clone(),
    });
    deps.wake_ui();
}

fn finish_failed(
    deps: &Arc<EngineDeps>,
    entry: &Entry,
    kind: DownloadFailureKind,
    detail: String,
    retryable: bool,
) {
    entry.progress.freeze();
    set_status(
        deps,
        entry,
        DownloadStatus::Failed {
            kind,
            detail: detail.clone(),
            retryable,
        },
    );
    deps.persist_entry(entry);
    deps.push_event(DownloadEvent::Failed {
        id: entry.id,
        video_id: entry.request.video_id.clone(),
        kind,
        detail,
        retryable,
    });
    deps.wake_ui();
}
