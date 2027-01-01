//! Download manager: transfer engine.
//!
//! One tokio task per queued download item. Active transfers are bounded by
//! a shared semaphore (`MAX_ACTIVE_TRANSFERS`); each item downloads its
//! tracks in bounded Range chunks into hidden `.part` siblings and
//! finalizes them with an atomic rename. HTTP Range responses are validated
//! before a single byte is appended (`206` must carry a matching
//! `Content-Range`; a `200` is only accepted from offset 0), so incompatible
//! or corrupted server responses never contaminate a partial file.

use std::collections::{BTreeMap, HashMap};
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::api::{BroadcastKind, PlayerStreams};
use crate::streams::chunked::alternate_cdn_host;
use crate::streams::resolver::{
    fetch_watch_with_player_base, refresh_player_streams_from_base, url_expires_at,
    url_is_expiring_soon,
};

use super::merge;
use super::model::{
    DownloadDestination, DownloadEvent, DownloadFailureKind, DownloadKind, DownloadNetPhase,
    DownloadQualityChoice, DownloadStatus,
};
use super::paths;
use super::{EngineDeps, Entry};

/// Concurrent active transfers across all profiles.
pub(crate) const MAX_ACTIVE_TRANSFERS: usize = 2;
/// Range chunk requested per HTTP GET (bounded memory, prompt cancel).
pub(crate) const CHUNK_BYTES: u64 = 1024 * 1024;
/// Larger Range chunk used in parallel mode for tracks > 8 MiB.
pub(crate) const PARALLEL_CHUNK_BYTES: u64 = 2 * 1024 * 1024;
/// Tracks strictly larger than this use `PARALLEL_CHUNK_BYTES` in parallel mode.
const PARALLEL_LARGE_THRESHOLD: u64 = 8 * 1024 * 1024;
/// Concurrent Range workers per active track once Range support is proven.
pub(crate) const PARALLEL_WORKERS: usize = 4;
/// Maximum chunks buffered out of order ahead of the contiguous `.part` prefix.
const MAX_BUFFERED_CHUNKS: usize = PARALLEL_WORKERS * 2;
/// Slow-drip detection window (matches `streams::chunked`).
const SLOW_DRIP_WINDOW: Duration = Duration::from_secs(2);
/// Minimum bytes expected within `SLOW_DRIP_WINDOW` before rotating socket/host.
const SLOW_DRIP_MIN_BYTES: u64 = 64 * 1024;
/// Minimum interval between `sync_all()` durability flushes while streaming.
const SYNC_INTERVAL: Duration = Duration::from_secs(5);
/// Hard cap on transient failures per transfer before giving up.
const MAX_TRANSIENT_ATTEMPTS: u32 = 8;
/// Hard cap on 429/Retry-After waits per transfer.
const MAX_THROTTLE_WAITS: u32 = 5;
/// Re-resolve attempts (expired URL / 403) per item run.
const MAX_RERESOLVES: u32 = 4;
/// Mid-transfer 401/403 rejections treated as transient (rate limiting)
/// before the URL is declared dead and re-resolved. A rejection that
/// survives these bounded backoffs escalates to a URL refresh.
const MAX_FORBIDDEN_RETRIES: u32 = 3;
/// Backoff before escalating a mid-transfer rejection: 500 ms, 1 s, 2 s
/// — long enough to ride out short rate-limit windows without stalling
/// a genuinely revoked URL for long.
fn forbidden_backoff(attempt: u32) -> Duration {
    Duration::from_millis(500 * (1u64 << (attempt - 1).min(3)))
}
/// Header wait for a chunk response.
const HEADER_TIMEOUT: Duration = Duration::from_secs(20);
/// Per-read deadline while streaming a chunk body.
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Shorter per-read deadline for parallel workers so dead sockets rotate fast.
const WORKER_READ_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a resolved source URL must still live before use.
const URL_EXPIRY_MARGIN_SECS: u64 = 90;
/// Aggregate download ceiling (bytes per second) while local playback is
/// active, so a download never starves the player's HTTP budget.
const PLAYBACK_LIMIT_BPS: f64 = 4.0 * 1024.0 * 1024.0;
/// Pause/poll interval while queued for a transfer slot.
const QUEUE_POLL: Duration = Duration::from_millis(200);
/// While an item is Running, no verified arrival for at least this long
/// puts its live network phase into `WaitingForConnection` (the honest
/// "transfer is moving nowhere" status; no connectivity claim is made).
/// Deliberately below the 2 s worker slow-drip window so a silent stall is
/// surfaced before the workers even classify it.
const NET_STALL_AFTER: Duration = Duration::from_millis(1200);
/// How often the transfer loops re-check for that inactivity while their
/// in-flight requests are silent. This is not a connectivity poller — it
/// only inspects the engine's own arrival timestamps.
const NET_STALL_POLL: Duration = Duration::from_millis(250);
/// A speed window whose start is older than this is considered stale (the
/// transfer was interrupted or idle) and is re-anchored instead of letting
/// the idle gap leak into the next speed sample.
const NET_WINDOW_STALE_AFTER: Duration = Duration::from_millis(1000);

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
///
/// Two layers of truth are tracked per track:
/// - `tracks` — the contiguous, on-disk (committed) prefix a resume trusts;
/// - `buffered` — fully verified bytes already received by parallel Range
///   workers but still waiting for their turn in the reorder buffer.
///
/// Reported progress is the sum of both (actual verified transferred
/// bytes): while workers stream out-of-order chunks ahead of the
/// contiguous prefix, the readout keeps moving instead of freezing and
/// jumping when the gap finally closes. Buffered bytes are counted exactly
/// once (at arrival) and moved — never re-counted — to the committed layer
/// when the chunk is written; they are dropped when a buffer is discarded
/// (pause/cancel/restart), so the readout never fabricates progress beyond
/// what was actually received.
pub(crate) struct ProgressShared {
    tracks: Mutex<HashMap<&'static str, u64>>,
    buffered: Mutex<HashMap<&'static str, u64>>,
    total: Mutex<Option<u64>>,
    speed_bps: Mutex<f64>,
    window: Mutex<(Instant, u64)>,
    /// Live network phase for the UI (engine-written, never persisted).
    net_phase: Mutex<DownloadNetPhase>,
    /// Timestamp of the last verified byte arrival.
    last_arrival: Mutex<Instant>,
    notices: Mutex<Vec<String>>,
}

impl ProgressShared {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            tracks: Mutex::new(HashMap::new()),
            buffered: Mutex::new(HashMap::new()),
            total: Mutex::new(None),
            speed_bps: Mutex::new(0.0),
            window: Mutex::new((Instant::now(), 0)),
            net_phase: Mutex::new(DownloadNetPhase::Downloading),
            last_arrival: Mutex::new(Instant::now()),
            notices: Mutex::new(Vec::new()),
        })
    }

    /// Feed the speed/ETA window with `n` received bytes. Returns true when
    /// the UI should be woken (throttled to ~2 Hz inside).
    ///
    /// The window is gap-aware: when the previous sample started more than
    /// `NET_WINDOW_STALE_AFTER` ago (an interruption/idle gap — no bytes
    /// arrived to close it), it is re-anchored to now instead of dividing
    /// the new arrivals by a duration that includes the idle gap. Without
    /// this, the first sample after a reconnect understates the true rate
    /// by the whole outage length and drags the smoothed speed down with it.
    fn feed_window(&self, n: u64) -> bool {
        let now = Instant::now();
        let mut window = self.window.lock().unwrap_or_else(|e| e.into_inner());
        if now.duration_since(window.0) > NET_WINDOW_STALE_AFTER {
            // Stale window: drop the idle gap, start measuring from now.
            *window = (now, 0);
        }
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
            return true;
        }
        false
    }

    /// Record a verified arrival and keep the network phase honest:
    /// bytes moving again means the transfer is downloading again.
    fn note_arrival(&self) -> bool {
        let mut last = self.last_arrival.lock().unwrap_or_else(|e| e.into_inner());
        *last = Instant::now();
        drop(last);
        self.clear_net_stall()
    }

    /// Record wire-level activity of `n` received bytes: a parallel
    /// worker reading a piece of its in-flight chunk feeds the speed
    /// window there (piece reads are spread across the flow time, so the
    /// readout stays smooth even when chunk *completions* bunch up in
    /// lockstep across equally-paced connections) and keeps the
    /// inactivity heuristic honest during healthy transfers of large
    /// chunks. The bytes only count as *progress* at chunk completion
    /// (see `add_buffered`), so a retried range is never double-counted
    /// in the progress readout.
    fn note_wire_activity(&self, n: u64) -> bool {
        let mut last = self.last_arrival.lock().unwrap_or_else(|e| e.into_inner());
        *last = Instant::now();
        drop(last);
        self.feed_window(n)
    }

    /// Move the live network phase back to `Downloading` when it was
    /// stalled. Returns true when the UI should be woken.
    fn clear_net_stall(&self) -> bool {
        let mut phase = self.net_phase.lock().unwrap_or_else(|e| e.into_inner());
        if *phase == DownloadNetPhase::Downloading {
            return false;
        }
        *phase = DownloadNetPhase::Downloading;
        true
    }

    /// Enter a stalled/retrying network phase (engine-written; also
    /// exercised directly by the manager tests). The speed window is
    /// re-anchored so the coming idle gap can never leak into the next
    /// speed sample. The (possibly stale) speed value itself is *not*
    /// zeroed here: the Downloads UI hides speed and ETA while the phase
    /// is not `Downloading`, so zeroing would only risk wiping an
    /// in-flight measurement window under load. Returns true when the UI
    /// should be woken.
    pub(crate) fn enter_net_phase(&self, phase: DownloadNetPhase) -> bool {
        let mut cur = self.net_phase.lock().unwrap_or_else(|e| e.into_inner());
        if *cur == phase {
            return false;
        }
        *cur = phase;
        drop(cur);
        let mut window = self.window.lock().unwrap_or_else(|e| e.into_inner());
        *window = (Instant::now(), 0);
        true
    }

    /// Inactivity check run from the transfer loops while in-flight requests
    /// are silent: once no verified byte arrived for `NET_STALL_AFTER`, the
    /// item's network phase becomes `WaitingForConnection`. Returns true
    /// when the UI should be woken. (Also exercised directly by tests.)
    pub(crate) fn check_net_stall(&self) -> bool {
        let stalled = {
            let phase = self.net_phase.lock().unwrap_or_else(|e| e.into_inner());
            if *phase != DownloadNetPhase::Downloading {
                return false;
            }
            let last = self.last_arrival.lock().unwrap_or_else(|e| e.into_inner());
            last.elapsed() >= NET_STALL_AFTER
        };
        if stalled {
            self.enter_net_phase(DownloadNetPhase::WaitingForConnection)
        } else {
            false
        }
    }

    pub(crate) fn net_phase(&self) -> DownloadNetPhase {
        *self.net_phase.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Record `n` freshly written contiguous bytes for a track (sequential
    /// streaming: arrival and commit coincide). Returns true when the UI
    /// should be woken.
    pub(crate) fn add_bytes(&self, tag: &'static str, n: u64) -> bool {
        {
            let mut tracks = self.tracks.lock().unwrap_or_else(|e| e.into_inner());
            let slot = tracks.entry(tag).or_insert(0);
            *slot = slot.saturating_add(n);
        }
        let wake_stall = self.note_arrival();
        let wake = self.feed_window(n);
        wake_stall || wake
    }

    /// Record `n` bytes of a fully verified chunk that was received by a
    /// parallel worker but is buffered out of order (not on disk yet).
    /// Counted exactly once, at arrival — a retried range that was never
    /// delivered is never counted, and a delivered range is never counted
    /// twice. Returns true when the UI should be woken.
    pub(crate) fn add_buffered(&self, tag: &'static str, n: u64) -> bool {
        {
            let mut buffered = self.buffered.lock().unwrap_or_else(|e| e.into_inner());
            let slot = buffered.entry(tag).or_insert(0);
            *slot = slot.saturating_add(n);
        }
        // The speed window was already fed at wire granularity (piece
        // reads) — feeding it again here would double-count the chunk.
        self.note_arrival()
    }

    /// Move `n` buffered bytes of a track onto the contiguous on-disk prefix
    /// (the chunk was written). The UI-visible total is unchanged — the
    /// bytes were already counted at arrival — so the speed window is not
    /// touched. `set_track` remains the authoritative re-anchor.
    pub(crate) fn commit_buffered(&self, tag: &'static str, n: u64) {
        {
            let mut buffered = self.buffered.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(slot) = buffered.get_mut(tag) {
                *slot = slot.saturating_sub(n);
            }
        }
        let mut tracks = self.tracks.lock().unwrap_or_else(|e| e.into_inner());
        let slot = tracks.entry(tag).or_insert(0);
        *slot = slot.saturating_add(n);
    }

    /// Drop a track's buffered (not yet contiguous) bytes — the reorder
    /// buffer of a finished parallel phase is discarded, so those bytes
    /// must stop counting (they are re-fetched on the next attempt).
    pub(crate) fn clear_buffered(&self, tag: &'static str) {
        self.buffered
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(tag);
    }

    /// Set the authoritative on-disk byte count for a track (resume,
    /// restart-from-zero, completion). Re-anchoring the disk truth
    /// invalidates any pending buffer for the track.
    pub(crate) fn set_track(&self, tag: &'static str, bytes: u64) {
        {
            let mut tracks = self.tracks.lock().unwrap_or_else(|e| e.into_inner());
            tracks.insert(tag, bytes);
        }
        self.buffered
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(tag);
    }

    /// Actual verified transferred bytes: committed prefix plus buffered
    /// verified chunks.
    pub(crate) fn downloaded(&self) -> u64 {
        let committed: u64 = self
            .tracks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .sum();
        let buffered: u64 = self
            .buffered
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .sum();
        committed.saturating_add(buffered)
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
    /// linger in the UI. Transfers have settled by the time this runs, so
    /// any stray buffered count is dropped too (defensive).
    pub(crate) fn freeze(&self) {
        // Lock order matches `feed_window` (window before speed) so the
        // two never deadlock against each other.
        let mut window = self.window.lock().unwrap_or_else(|e| e.into_inner());
        *window = (Instant::now(), 0);
        drop(window);
        let mut speed = self.speed_bps.lock().unwrap_or_else(|e| e.into_inner());
        *speed = 0.0;
        drop(speed);
        // A settled/paused/terminal item starts its next run downloading;
        // its stall phase must not leak into the paused readout.
        let mut phase = self.net_phase.lock().unwrap_or_else(|e| e.into_inner());
        *phase = DownloadNetPhase::Downloading;
        drop(phase);
        let mut last = self.last_arrival.lock().unwrap_or_else(|e| e.into_inner());
        *last = Instant::now();
        drop(last);
        self.buffered
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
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
    /// The transfer URL expired or was rejected; re-resolve and
    /// continue. `rejected` distinguishes an HTTP 401/403 rejection (the
    /// source kept refusing) from an expiry-driven refresh.
    NeedsReResolve { rejected: bool },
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
    force_close: bool,
) -> Validated {
    let range = match end_inclusive {
        Some(e) => format!("bytes={start}-{e}"),
        None => format!("bytes={start}-"),
    };
    let mut req = http
        .get(url)
        .header("User-Agent", ua)
        .header("Range", range)
        .timeout(HEADER_TIMEOUT);
    if force_close {
        req = req.header("Connection", "close");
    }
    let resp = match req.send().await {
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

/// Shared active CDN URL across parallel workers so a single slow-drip or 403
/// rotates every subsequent request onto the alternate `*.googlevideo.com` host.
struct SharedUrl {
    url: Mutex<String>,
    swapped: AtomicBool,
}

impl SharedUrl {
    fn new(url: String) -> Arc<Self> {
        Arc::new(Self {
            url: Mutex::new(url),
            swapped: AtomicBool::new(false),
        })
    }

    fn current(&self) -> String {
        self.url.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn rotate_once(&self, failed_url: &str) -> String {
        let mut guard = self.url.lock().unwrap_or_else(|e| e.into_inner());
        if *guard != failed_url {
            return guard.clone();
        }
        if !self.swapped.load(Ordering::Acquire)
            && let Some(alt) = alternate_cdn_host(&guard)
        {
            *guard = alt.clone();
            self.swapped.store(true, Ordering::Release);
            return alt;
        }
        guard.clone()
    }
}

fn parallel_chunk_bytes(total: u64) -> u64 {
    if total > PARALLEL_LARGE_THRESHOLD {
        PARALLEL_CHUNK_BYTES
    } else {
        CHUNK_BYTES
    }
}

fn sync_if_due(file: &mut std::fs::File, last_sync: &mut Instant, dirty: &mut bool) {
    if *dirty && last_sync.elapsed() >= SYNC_INTERVAL {
        let _ = file.flush();
        let _ = file.sync_all();
        *last_sync = Instant::now();
        *dirty = false;
    }
}

fn sync_now(file: &mut std::fs::File, last_sync: &mut Instant, dirty: &mut bool) {
    if *dirty {
        let _ = file.flush();
        let _ = file.sync_all();
        *last_sync = Instant::now();
        *dirty = false;
    }
}

fn current_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Transfer one track into `partial`. Appends only validated range data;
/// probes chunk 0 (or the resume offset) sequentially to confirm Range
/// support, then fans out to `PARALLEL_WORKERS` concurrent Range workers with
/// bounded out-of-order reassembly, slow-drip detection, `Connection: close`
/// socket rotation, and `alternate_cdn_host` failover.
pub(crate) async fn transfer_track(
    deps: &Arc<EngineDeps>,
    entry: &Arc<Entry>,
    track: &mut TrackSpec,
    ua: &str,
    partial: &std::path::Path,
    tag: &'static str,
    other_total_hint: Option<u64>,
) -> TransferOutcome {
    // Open (create) the partial file once and keep the handle open across
    // chunks. Avoid `.append(true)` because on Windows `FILE_APPEND_DATA`
    // without `FILE_WRITE_DATA` causes `set_len(0)` to fail with
    // ERROR_ACCESS_DENIED.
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
        let _ = file.sync_all();
        len = 0;
        progress_set_track(entry, tag, 0);
        progress_note(
            entry,
            "discarded a partial file that exceeded the source size".to_owned(),
        );
    }
    if let Err(e) = file.seek(SeekFrom::Start(len)) {
        return io_failed(e, true);
    }
    progress_set_track(entry, tag, len);

    let mut restarts: u32 = 0;
    let mut transient: u32 = 0;
    let mut throttles: u32 = 0;
    let mut forbidden: u32 = 0;
    let mut last_len: Option<u64> = None;
    let mut force_close = false;
    let mut slow_rotations: u32 = 0;
    let mut swapped_host = false;
    let mut last_sync = Instant::now();
    let mut dirty = false;
    let mut probe_confirmed_range = false;

    loop {
        if control_cancelled(entry) {
            let _ = file.flush();
            return TransferOutcome::Cancelled;
        }
        if control_paused(entry) {
            sync_now(&mut file, &mut last_sync, &mut dirty);
            return TransferOutcome::Paused;
        }
        if let Some(total) = track.total_hint
            && len >= total
        {
            sync_now(&mut file, &mut last_sync, &mut dirty);
            return TransferOutcome::Completed;
        }

        // Refresh the transfer URL close to expiry.
        if url_is_expiring_soon(&track.url, current_epoch_secs(), URL_EXPIRY_MARGIN_SECS) {
            sync_now(&mut file, &mut last_sync, &mut dirty);
            return TransferOutcome::NeedsReResolve { rejected: false };
        }

        // Once the initial sequential Range probe confirms 206 support with a
        // known total and more than one chunk remains, fan out in parallel.
        if probe_confirmed_range
            && let Some(total) = track.total_hint
            && total.saturating_sub(len) > parallel_chunk_bytes(total)
        {
            let shared_url = SharedUrl::new(track.url.clone());
            shared_url.swapped.store(swapped_host, Ordering::Release);
            let ctx = ParallelCtx {
                deps: Arc::clone(deps),
                entry,
                ua,
                tag,
                total,
                chunk_size: parallel_chunk_bytes(total),
                shared_url: Arc::clone(&shared_url),
            };
            let outcome = transfer_parallel(
                &ctx,
                &mut file,
                &mut len,
                &mut transient,
                &mut throttles,
                &mut forbidden,
                &mut last_sync,
                &mut dirty,
            )
            .await;
            // The parallel phase is over: its reorder buffer is gone, so
            // any buffered (not yet contiguous) bytes of this track stop
            // counting — from here on the on-disk prefix is the only truth.
            // This must precede every outcome's sync/persist below so a
            // paused/failed record never persists buffered bytes.
            entry.progress.clear_buffered(tag);
            track.url = shared_url.current();
            swapped_host = shared_url.swapped.load(Ordering::Acquire);
            match outcome {
                ParallelOutcome::Completed => {
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::Completed;
                }
                ParallelOutcome::Paused => {
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::Paused;
                }
                ParallelOutcome::Cancelled => {
                    let _ = file.flush();
                    return TransferOutcome::Cancelled;
                }
                ParallelOutcome::NeedsReResolve { rejected } => {
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::NeedsReResolve { rejected };
                }
                ParallelOutcome::RangeBroken { written } => {
                    if let Some(total) = track.total_hint
                        && written >= total
                    {
                        sync_now(&mut file, &mut last_sync, &mut dirty);
                        return TransferOutcome::Completed;
                    }
                    if restarts == 0 && written > 0 {
                        restarts += 1;
                        if let Err(e) = reset_partial_to_zero(&mut file, &mut len) {
                            return io_failed(e, true);
                        }
                        last_sync = Instant::now();
                        dirty = false;
                        last_len = None;
                        probe_confirmed_range = false;
                        progress_set_track(entry, tag, 0);
                        progress_note(
                            entry,
                            "the source returned an invalid Range response; restarted from zero"
                                .to_owned(),
                        );
                        continue;
                    }
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::Failed {
                        kind: DownloadFailureKind::SourceUnavailable,
                        detail: "the source returned incompatible Range responses".to_owned(),
                        retryable: true,
                    };
                }
                ParallelOutcome::Failed {
                    kind,
                    detail,
                    retryable,
                } => {
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::Failed {
                        kind,
                        detail,
                        retryable,
                    };
                }
            }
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
        match fetch_chunk(&deps.http, ua, &track.url, len, end_inclusive, force_close).await {
            Validated::Partial { body, total } => {
                if total != track.total_hint {
                    // The server's Content-Range total is authoritative.
                    track.total_hint = total;
                    progress_set_total(entry, combined_total(track.total_hint, other_total_hint));
                }
                let expected = body.content_length();
                let check_slow = slow_rotations < 2;
                match stream_body(
                    deps,
                    entry,
                    body,
                    &mut file,
                    &mut len,
                    tag,
                    expected,
                    check_slow,
                    &mut last_sync,
                    &mut dirty,
                )
                .await
                {
                    BodyOutcome::Ended => {
                        let advanced = len > last_len.unwrap_or(0);
                        probe_confirmed_range = total.is_some() && advanced;
                        if advanced {
                            force_close = false;
                            slow_rotations = 0;
                            forbidden = 0;
                        }
                        continue;
                    }
                    BodyOutcome::SlowDrip => {
                        force_close = true;
                        slow_rotations = slow_rotations.saturating_add(1);
                        if !swapped_host && let Some(alt) = alternate_cdn_host(&track.url) {
                            track.url = alt;
                            swapped_host = true;
                            slow_rotations = 1;
                        }
                        // Allow retry from the updated offset without burning
                        // transient budget if bytes already advanced.
                        if last_len.is_some_and(|prev| len > prev) {
                            last_len = None;
                        }
                        continue;
                    }
                    BodyOutcome::WriteFailed(kind, detail) => {
                        sync_now(&mut file, &mut last_sync, &mut dirty);
                        return TransferOutcome::Failed {
                            kind,
                            detail,
                            retryable: true,
                        };
                    }
                    BodyOutcome::Cancelled => {
                        let _ = file.flush();
                        return TransferOutcome::Cancelled;
                    }
                    BodyOutcome::Paused => {
                        sync_now(&mut file, &mut last_sync, &mut dirty);
                        return TransferOutcome::Paused;
                    }
                }
            }
            Validated::Full { body, total } => {
                if len > 0 {
                    // Cannot append a full-body response to a partial.
                    if restarts == 0 {
                        restarts += 1;
                        if let Err(e) = reset_partial_to_zero(&mut file, &mut len) {
                            return io_failed(e, true);
                        }
                        last_sync = Instant::now();
                        dirty = false;
                        last_len = None;
                        probe_confirmed_range = false;
                        progress_set_track(entry, tag, 0);
                        progress_note(
                            entry,
                            "the source stopped honouring Range; restarted the download from zero"
                                .to_owned(),
                        );
                        continue;
                    }
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::Failed {
                        kind: DownloadFailureKind::SourceUnavailable,
                        detail: "the source stopped honouring Range requests".to_owned(),
                        retryable: true,
                    };
                }
                track.total_hint = total;
                progress_set_total(entry, combined_total(track.total_hint, other_total_hint));
                let check_slow = slow_rotations < 2;
                match stream_body(
                    deps,
                    entry,
                    body,
                    &mut file,
                    &mut len,
                    tag,
                    total,
                    check_slow,
                    &mut last_sync,
                    &mut dirty,
                )
                .await
                {
                    BodyOutcome::Ended => {
                        if let Some(t) = track.total_hint
                            && len >= t
                        {
                            sync_now(&mut file, &mut last_sync, &mut dirty);
                            return TransferOutcome::Completed;
                        }
                        continue;
                    }
                    BodyOutcome::SlowDrip => {
                        force_close = true;
                        slow_rotations = slow_rotations.saturating_add(1);
                        if !swapped_host && let Some(alt) = alternate_cdn_host(&track.url) {
                            track.url = alt;
                            swapped_host = true;
                            slow_rotations = 1;
                        }
                        if last_len.is_some_and(|prev| len > prev) {
                            last_len = None;
                        }
                        continue;
                    }
                    BodyOutcome::WriteFailed(kind, detail) => {
                        sync_now(&mut file, &mut last_sync, &mut dirty);
                        return TransferOutcome::Failed {
                            kind,
                            detail,
                            retryable: true,
                        };
                    }
                    BodyOutcome::Cancelled => {
                        let _ = file.flush();
                        return TransferOutcome::Cancelled;
                    }
                    BodyOutcome::Paused => {
                        sync_now(&mut file, &mut last_sync, &mut dirty);
                        return TransferOutcome::Paused;
                    }
                }
            }
            Validated::RangeBroken => {
                if let Some(total) = track.total_hint
                    && len >= total
                {
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::Completed;
                }
                if restarts == 0 && len > 0 {
                    restarts += 1;
                    if let Err(e) = reset_partial_to_zero(&mut file, &mut len) {
                        return io_failed(e, true);
                    }
                    last_sync = Instant::now();
                    dirty = false;
                    last_len = None;
                    probe_confirmed_range = false;
                    progress_set_track(entry, tag, 0);
                    progress_note(
                        entry,
                        "the source returned an invalid Range response; restarted from zero"
                            .to_owned(),
                    );
                    continue;
                }
                sync_now(&mut file, &mut last_sync, &mut dirty);
                return TransferOutcome::Failed {
                    kind: DownloadFailureKind::SourceUnavailable,
                    detail: "the source returned incompatible Range responses".to_owned(),
                    retryable: true,
                };
            }
            Validated::Forbidden => {
                if !swapped_host && let Some(alt) = alternate_cdn_host(&track.url) {
                    track.url = alt;
                    swapped_host = true;
                    force_close = true;
                    last_len = None;
                    continue;
                }
                // A mid-transfer 403 is not automatically URL expiry: the
                // token was minted for hours and served bytes seconds ago,
                // so transient rejection (rate limiting) is far more
                // likely. Back off and retry the same URL with a fresh
                // connection; only a rejection that survives these
                // bounded backoffs escalates to a re-resolve.
                if forbidden >= MAX_FORBIDDEN_RETRIES {
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::NeedsReResolve { rejected: true };
                }
                forbidden += 1;
                force_close = true;
                if !sleep_cancellable(entry, forbidden_backoff(forbidden)).await {
                    let _ = file.flush();
                    return TransferOutcome::Cancelled;
                }
            }
            Validated::Throttled(wait) => {
                if throttles >= MAX_THROTTLE_WAITS {
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::Failed {
                        kind: DownloadFailureKind::Network,
                        detail: "the source kept throttling the download".to_owned(),
                        retryable: true,
                    };
                }
                throttles += 1;
                force_close = true;
                if !sleep_cancellable(entry, wait).await {
                    let _ = file.flush();
                    return TransferOutcome::Cancelled;
                }
            }
            Validated::Transient => {
                if transient >= MAX_TRANSIENT_ATTEMPTS {
                    sync_now(&mut file, &mut last_sync, &mut dirty);
                    return TransferOutcome::Failed {
                        kind: DownloadFailureKind::Network,
                        detail: "repeated network interruptions".to_owned(),
                        retryable: true,
                    };
                }
                transient += 1;
                force_close = true;
                if !swapped_host && let Some(alt) = alternate_cdn_host(&track.url) {
                    track.url = alt;
                    swapped_host = true;
                }
                // A transport attempt failed and the engine is about to
                // back off and retry with a fresh connection — surface
                // that honestly instead of a stale "Downloading" readout.
                if entry
                    .progress
                    .enter_net_phase(DownloadNetPhase::RetryingConnection)
                {
                    deps.wake_ui();
                }
                let backoff =
                    Duration::from_millis(400 * u64::from(transient)).min(Duration::from_secs(8));
                if !sleep_cancellable(entry, backoff).await {
                    let _ = file.flush();
                    return TransferOutcome::Cancelled;
                }
            }
            Validated::Fatal(detail) => {
                sync_now(&mut file, &mut last_sync, &mut dirty);
                return TransferOutcome::Failed {
                    kind: DownloadFailureKind::SourceUnavailable,
                    detail,
                    retryable: false,
                };
            }
        }
    }
}

fn reset_partial_to_zero(file: &mut std::fs::File, len: &mut u64) -> std::io::Result<()> {
    file.set_len(0)?;
    file.seek(SeekFrom::Start(0))?;
    file.sync_all()?;
    *len = 0;
    Ok(())
}

struct ParallelCtx<'a> {
    deps: Arc<EngineDeps>,
    entry: &'a Arc<Entry>,
    ua: &'a str,
    tag: &'static str,
    total: u64,
    chunk_size: u64,
    shared_url: Arc<SharedUrl>,
}

enum ParallelOutcome {
    Completed,
    Paused,
    Cancelled,
    NeedsReResolve {
        rejected: bool,
    },
    RangeBroken {
        written: u64,
    },
    Failed {
        kind: DownloadFailureKind,
        detail: String,
        retryable: bool,
    },
}

enum WorkerChunkResult {
    Data {
        start: u64,
        end: u64,
        bytes: Vec<u8>,
    },
    RangeBroken,
    Forbidden {
        start: u64,
        end: u64,
    },
    Throttled {
        start: u64,
        end: u64,
        wait: Duration,
    },
    Transient {
        start: u64,
        end: u64,
    },
    Fatal(String),
}

#[allow(clippy::too_many_arguments)]
async fn fetch_parallel_chunk(
    http: reqwest::Client,
    ua: String,
    shared_url: Arc<SharedUrl>,
    progress: Arc<ProgressShared>,
    deps: Arc<EngineDeps>,
    start: u64,
    end: u64,
    expected_total: u64,
) -> WorkerChunkResult {
    for attempt in 0..3u32 {
        let active_url = shared_url.current();
        let force_close = attempt > 0;
        let check_slow = attempt < 2;
        match fetch_chunk(&http, &ua, &active_url, start, Some(end), force_close).await {
            Validated::Partial { body, total } => {
                if let Some(t) = total
                    && t != expected_total
                {
                    return WorkerChunkResult::RangeBroken;
                }
                let range_len = end - start + 1;
                let cr_len = match body
                    .headers()
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_content_range)
                {
                    Some((s, e, _)) if s == start && e >= s && e <= end => e - s + 1,
                    Some(_) => return WorkerChunkResult::RangeBroken,
                    None => range_len,
                };
                match read_chunk_into_vec(body, cr_len, check_slow, &progress, &deps).await {
                    Ok(bytes) => {
                        return WorkerChunkResult::Data { start, end, bytes };
                    }
                    Err(ChunkReadErr::SlowDrip) => {
                        let _ = shared_url.rotate_once(&active_url);
                        if attempt == 2 {
                            return WorkerChunkResult::Transient { start, end };
                        }
                        continue;
                    }
                    Err(ChunkReadErr::Io) => {
                        let _ = shared_url.rotate_once(&active_url);
                        if attempt == 2 {
                            return WorkerChunkResult::Transient { start, end };
                        }
                        tokio::time::sleep(Duration::from_millis(120 * u64::from(attempt + 1)))
                            .await;
                        continue;
                    }
                }
            }
            Validated::Full { .. } | Validated::RangeBroken => {
                return WorkerChunkResult::RangeBroken;
            }
            Validated::Forbidden => {
                let next = shared_url.rotate_once(&active_url);
                if next != active_url && attempt < 2 {
                    continue;
                }
                return WorkerChunkResult::Forbidden { start, end };
            }
            Validated::Throttled(wait) => {
                return WorkerChunkResult::Throttled { start, end, wait };
            }
            Validated::Transient => {
                let _ = shared_url.rotate_once(&active_url);
                if attempt == 2 {
                    return WorkerChunkResult::Transient { start, end };
                }
                tokio::time::sleep(Duration::from_millis(120 * u64::from(attempt + 1))).await;
            }
            Validated::Fatal(detail) => return WorkerChunkResult::Fatal(detail),
        }
    }
    WorkerChunkResult::Transient { start, end }
}

enum ChunkReadErr {
    SlowDrip,
    Io,
}

async fn read_chunk_into_vec(
    mut body: reqwest::Response,
    expected_len: u64,
    check_slow: bool,
    progress: &ProgressShared,
    deps: &EngineDeps,
) -> Result<Vec<u8>, ChunkReadErr> {
    let mut buf = Vec::with_capacity((expected_len as usize).min(256 * 1024));
    let mut last_rate_check = Instant::now();
    let mut bytes_at_check: u64 = 0;
    loop {
        let chunk = match tokio::time::timeout(WORKER_READ_TIMEOUT, body.chunk()).await {
            Ok(Ok(Some(c))) => c,
            Ok(Ok(None)) => break,
            Ok(Err(_)) | Err(_) => return Err(ChunkReadErr::Io),
        };
        if chunk.is_empty() {
            continue;
        }
        // Wire-level activity: bytes are moving on this connection, so
        // the transfer is not stalled even though the chunk has not
        // completed (and its bytes do not count as progress yet). The
        // speed window is fed here — piece reads are spread across the
        // flow time, keeping the readout smooth when chunk completions
        // bunch up across equally-paced connections.
        if progress.note_wire_activity(chunk.len() as u64) {
            deps.wake_ui();
        }
        let next_len = (buf.len() as u64).saturating_add(chunk.len() as u64);
        if next_len > expected_len {
            return Err(ChunkReadErr::Io);
        }
        buf.extend_from_slice(&chunk);
        if check_slow
            && expected_len >= SLOW_DRIP_MIN_BYTES
            && last_rate_check.elapsed() >= SLOW_DRIP_WINDOW
        {
            let delta = next_len.saturating_sub(bytes_at_check);
            let remaining = expected_len.saturating_sub(next_len);
            if remaining > 32 * 1024 && delta < SLOW_DRIP_MIN_BYTES {
                return Err(ChunkReadErr::SlowDrip);
            }
            last_rate_check = Instant::now();
            bytes_at_check = next_len;
        }
    }
    if buf.len() as u64 != expected_len || buf.is_empty() {
        return Err(ChunkReadErr::Io);
    }
    Ok(buf)
}

#[allow(clippy::too_many_arguments)]
async fn transfer_parallel(
    ctx: &ParallelCtx<'_>,
    file: &mut std::fs::File,
    len: &mut u64,
    transient: &mut u32,
    throttles: &mut u32,
    forbidden: &mut u32,
    last_sync: &mut Instant,
    dirty: &mut bool,
) -> ParallelOutcome {
    let mut join_set: JoinSet<WorkerChunkResult> = JoinSet::new();
    let mut reorder: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
    let mut retry_queue: BTreeMap<u64, u64> = BTreeMap::new();
    let mut next_dispatch = *len;
    let mut window_bytes: u64 = 0;
    let mut window_start = Instant::now();
    let mut wake_pending = false;

    loop {
        if control_cancelled(ctx.entry) {
            join_set.abort_all();
            return ParallelOutcome::Cancelled;
        }
        if control_paused(ctx.entry) {
            join_set.abort_all();
            return ParallelOutcome::Paused;
        }
        if *len >= ctx.total {
            join_set.abort_all();
            if wake_pending {
                ctx.deps.persist_progress_checkpoint(ctx.entry);
            }
            return ParallelOutcome::Completed;
        }

        // Dispatch up to `PARALLEL_WORKERS` concurrent chunks, prioritizing
        // retries over new offsets so the contiguous prefix never starves.
        while join_set.len() < PARALLEL_WORKERS {
            let range = if let Some((&s, &e)) = retry_queue.first_key_value() {
                retry_queue.remove(&s);
                Some((s, e))
            } else if next_dispatch < ctx.total
                && reorder.len() + join_set.len() < MAX_BUFFERED_CHUNKS
            {
                let s = next_dispatch;
                let e = (s + ctx.chunk_size - 1).min(ctx.total - 1);
                next_dispatch = e + 1;
                Some((s, e))
            } else {
                None
            };
            let Some((start, end)) = range else { break };
            if url_is_expiring_soon(
                &ctx.shared_url.current(),
                current_epoch_secs(),
                URL_EXPIRY_MARGIN_SECS,
            ) {
                join_set.abort_all();
                return ParallelOutcome::NeedsReResolve { rejected: false };
            }
            let http = ctx.deps.http.clone();
            let ua = ctx.ua.to_owned();
            let shared_url = Arc::clone(&ctx.shared_url);
            let progress = Arc::clone(&ctx.entry.progress);
            let deps = Arc::clone(&ctx.deps);
            let total = ctx.total;
            join_set.spawn(async move {
                fetch_parallel_chunk(http, ua, shared_url, progress, deps, start, end, total).await
            });
        }

        if join_set.is_empty() {
            return ParallelOutcome::Completed;
        }

        let notified = ctx.entry.control.queue_wait.notified();
        tokio::pin!(notified);
        if control_cancelled(ctx.entry) {
            join_set.abort_all();
            return ParallelOutcome::Cancelled;
        }
        if control_paused(ctx.entry) {
            join_set.abort_all();
            return ParallelOutcome::Paused;
        }
        let joined = tokio::select! {
            biased;
            () = &mut notified => {
                continue;
            }
            res = join_set.join_next() => res,
            // While every in-flight request is silent, keep the network
            // phase honest: no verified arrival for NET_STALL_AFTER means
            // the item is waiting, not downloading. This only inspects
            // the engine's own arrival timestamps — no connectivity
            // probing of any kind.
            _ = tokio::time::sleep(NET_STALL_POLL) => {
                if ctx.entry.progress.check_net_stall() {
                    ctx.deps.wake_ui();
                }
                continue;
            }
        };
        let Some(res) = joined else { continue };
        let Ok(worker_res) = res else {
            join_set.abort_all();
            return ParallelOutcome::Failed {
                kind: DownloadFailureKind::Internal,
                detail: "download worker terminated unexpectedly".to_owned(),
                retryable: true,
            };
        };

        match worker_res {
            WorkerChunkResult::Data { start, end, bytes } => {
                let got = bytes.len() as u64;
                if start + got <= end {
                    // Valid shorter 206 slice; re-queue the remaining tail.
                    retry_queue.insert(start + got, end);
                }
                // Verified arrival: count the chunk's bytes the moment it
                // is fully received and validated, even though the
                // contiguous `.part` prefix cannot hold them yet — a slow
                // predecessor chunk no longer freezes the progress bar
                // while later chunks stream. A range already waiting in the
                // reorder buffer is never counted twice.
                if !reorder.contains_key(&start) {
                    let wake = ctx.entry.progress.add_buffered(ctx.tag, got);
                    if wake {
                        // The stalled phase just cleared (bytes moving
                        // again); the piece-level speed window feeds are
                        // woken by the workers themselves.
                        ctx.deps.wake_ui();
                    }
                    // Pacing is driven by received bytes (the workers,
                    // not the write path, consume the link).
                    window_bytes = window_bytes.saturating_add(got);
                }
                reorder.insert(start, bytes);
                let mut advanced = false;
                while let Some((&k, _)) = reorder.first_key_value() {
                    if k != *len {
                        break;
                    }
                    let buf = reorder.remove(&k).expect("checked first key");
                    if let Err(e) = file.write_all(&buf) {
                        join_set.abort_all();
                        let (kind, detail) = paths::classify_io_error(&e);
                        return ParallelOutcome::Failed {
                            kind: kind_from_str(kind),
                            detail,
                            retryable: true,
                        };
                    }
                    let n = buf.len() as u64;
                    *len = len.saturating_add(n);
                    *dirty = true;
                    advanced = true;
                    // Buffered bytes move onto the on-disk prefix. They
                    // were counted at arrival, so this moves — never
                    // re-counts — them to the committed layer.
                    ctx.entry.progress.commit_buffered(ctx.tag, n);
                }
                if advanced {
                    *transient = 0;
                    *forbidden = 0;
                    // Byte flow implies wire-level UI wakes since the last
                    // checkpoint (the workers wake on their piece feeds), so
                    // a completed sync interval persists a checkpoint — the
                    // same cadence the pre-D4A window emissions produced.
                    wake_pending = true;
                    let prev_dirty = *dirty;
                    sync_if_due(file, last_sync, dirty);
                    if prev_dirty && !*dirty && wake_pending {
                        ctx.deps.persist_progress_checkpoint(ctx.entry);
                        wake_pending = false;
                    }
                }
            }
            WorkerChunkResult::RangeBroken => {
                join_set.abort_all();
                return ParallelOutcome::RangeBroken { written: *len };
            }
            WorkerChunkResult::Forbidden { start, end } => {
                // Same classification as the sequential path: a
                // mid-transfer 403 is treated as a transient rejection
                // (rate limiting) first — the range is re-queued and the
                // dispatch loop backs off — and only escalates to a URL
                // refresh after the bounded streak survives.
                if *forbidden >= MAX_FORBIDDEN_RETRIES {
                    join_set.abort_all();
                    return ParallelOutcome::NeedsReResolve { rejected: true };
                }
                *forbidden += 1;
                retry_queue.insert(start, end);
                let backoff = forbidden_backoff(*forbidden);
                if !sleep_cancellable(ctx.entry, backoff).await {
                    join_set.abort_all();
                    return ParallelOutcome::Cancelled;
                }
            }
            WorkerChunkResult::Throttled { start, end, wait } => {
                if *throttles >= MAX_THROTTLE_WAITS {
                    join_set.abort_all();
                    return ParallelOutcome::Failed {
                        kind: DownloadFailureKind::Network,
                        detail: "the source kept throttling the download".to_owned(),
                        retryable: true,
                    };
                }
                *throttles += 1;
                retry_queue.insert(start, end);
                if !sleep_cancellable(ctx.entry, wait).await {
                    join_set.abort_all();
                    return ParallelOutcome::Cancelled;
                }
            }
            WorkerChunkResult::Transient { start, end } => {
                if *transient >= MAX_TRANSIENT_ATTEMPTS {
                    join_set.abort_all();
                    return ParallelOutcome::Failed {
                        kind: DownloadFailureKind::Network,
                        detail: "repeated network interruptions".to_owned(),
                        retryable: true,
                    };
                }
                *transient += 1;
                retry_queue.insert(start, end);
                // The worker exhausted its fresh-connection retries: the
                // engine is backing off before trying this range again.
                if ctx
                    .entry
                    .progress
                    .enter_net_phase(DownloadNetPhase::RetryingConnection)
                {
                    ctx.deps.wake_ui();
                }
                if join_set.is_empty() {
                    let backoff = Duration::from_millis(400 * u64::from(*transient))
                        .min(Duration::from_secs(8));
                    if !sleep_cancellable(ctx.entry, backoff).await {
                        join_set.abort_all();
                        return ParallelOutcome::Cancelled;
                    }
                }
            }
            WorkerChunkResult::Fatal(detail) => {
                join_set.abort_all();
                return ParallelOutcome::Failed {
                    kind: DownloadFailureKind::SourceUnavailable,
                    detail,
                    retryable: false,
                };
            }
        }

        // Pacing is driven by received bytes now (arrivals feed the
        // window), so it must run even when the contiguous prefix did not
        // advance this iteration.
        if window_bytes >= 256 * 1024 {
            ctx.deps.pacer.pace(window_bytes, window_start).await;
            window_bytes = 0;
            window_start = Instant::now();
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
    /// Transfer rate dropped below `SLOW_DRIP_MIN_BYTES` in `SLOW_DRIP_WINDOW`;
    /// caller should rotate socket/host and retry from `len`.
    SlowDrip,
    /// A local write failed (disk full, permissions, ...).
    WriteFailed(DownloadFailureKind, String),
    Cancelled,
    Paused,
}

#[allow(clippy::too_many_arguments)]
async fn stream_body(
    deps: &EngineDeps,
    entry: &Arc<Entry>,
    mut body: reqwest::Response,
    file: &mut std::fs::File,
    len: &mut u64,
    tag: &'static str,
    expected_len: Option<u64>,
    check_slow: bool,
    last_sync: &mut Instant,
    dirty: &mut bool,
) -> BodyOutcome {
    let mut window_bytes: u64 = 0;
    let mut window_start = Instant::now();
    let mut received: u64 = 0;
    let mut last_rate_check = Instant::now();
    let mut bytes_at_check: u64 = 0;
    let mut wake_pending = false;
    // Per-read deadline, reset by every arriving chunk (same semantics as
    // the previous `timeout(READ_TIMEOUT, ..)` wrap — the loop just also
    // ticks between reads so a silent stall is surfaced to the UI).
    let mut read_deadline = Instant::now() + READ_TIMEOUT;
    loop {
        let chunk = tokio::select! {
            biased;
            read = body.chunk() => match read {
                Ok(Some(c)) => c,
                Ok(None) | Err(_) => {
                    let prev_dirty = *dirty;
                    sync_if_due(file, last_sync, dirty);
                    if prev_dirty && !*dirty && wake_pending {
                        deps.persist_progress_checkpoint(entry);
                    }
                    return BodyOutcome::Ended;
                }
            },
            _ = tokio::time::sleep(NET_STALL_POLL) => {
                if Instant::now() >= read_deadline {
                    let prev_dirty = *dirty;
                    sync_if_due(file, last_sync, dirty);
                    if prev_dirty && !*dirty && wake_pending {
                        deps.persist_progress_checkpoint(entry);
                    }
                    return BodyOutcome::Ended;
                }
                // No data for a while: keep the network phase honest (no
                // connectivity probing — just the engine's own arrivals).
                if entry.progress.check_net_stall() {
                    deps.wake_ui();
                }
                continue;
            }
        };
        read_deadline = Instant::now() + READ_TIMEOUT;
        if chunk.is_empty() {
            continue;
        }
        // Cancellation checkpoint between bounded reads.
        if control_cancelled(entry) {
            let _ = file.flush();
            return BodyOutcome::Cancelled;
        }
        if control_paused(entry) {
            sync_now(file, last_sync, dirty);
            return BodyOutcome::Paused;
        }
        if let Err(e) = file.write_all(&chunk) {
            let (kind, detail) = paths::classify_io_error(&e);
            return BodyOutcome::WriteFailed(kind_from_str(kind), detail);
        }
        let n = chunk.len() as u64;
        *len = len.saturating_add(n);
        *dirty = true;
        received = received.saturating_add(n);
        let wake = entry.progress.add_bytes(tag, n);
        progress_set_track(entry, tag, *len);
        if wake {
            // Throttled UI wakeups (speed/ETA/bytes need a repaint ~2 Hz).
            deps.wake_ui();
            wake_pending = true;
        }
        window_bytes = window_bytes.saturating_add(n);
        // Pace the aggregate rate while playback is active.
        if window_bytes >= 256 * 1024 {
            deps.pacer.pace(window_bytes, window_start).await;
            window_bytes = 0;
            window_start = Instant::now();
        }
        if check_slow
            && expected_len.is_none_or(|e| e >= SLOW_DRIP_MIN_BYTES)
            && last_rate_check.elapsed() >= SLOW_DRIP_WINDOW
        {
            let delta = received.saturating_sub(bytes_at_check);
            let remaining = expected_len.map(|e| e.saturating_sub(received));
            if remaining.is_none_or(|r| r > 32 * 1024) && delta < SLOW_DRIP_MIN_BYTES {
                let prev_dirty = *dirty;
                sync_if_due(file, last_sync, dirty);
                if prev_dirty && !*dirty && wake_pending {
                    deps.persist_progress_checkpoint(entry);
                }
                return BodyOutcome::SlowDrip;
            }
            last_rate_check = Instant::now();
            bytes_at_check = received;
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
    // D4B.1: gate on the broadcast classification, not the legacy `is_live`
    // (which stays `true` forever on the archive VOD of a finished broadcast
    // through its `isLiveContent` fallback). Only an *active* or *upcoming*
    // broadcast is refused; a completed/archived broadcast is finite media
    // and proceeds through the ordinary eligibility checks below.
    match streams.broadcast_kind() {
        BroadcastKind::ActiveLive => {
            return Err((
                DownloadFailureKind::LiveStream,
                "live streams cannot be downloaded while they are live".to_owned(),
            ));
        }
        BroadcastKind::Upcoming => {
            return Err((
                DownloadFailureKind::LiveStream,
                "upcoming live broadcasts cannot be downloaded until they start".to_owned(),
            ));
        }
        // Conservative contradictory metadata (historical livestream claims
        // without finite media) falls through to the formats gate below,
        // which refuses it honestly as source-unavailable.
        BroadcastKind::Ambiguous => {}
        // Confirmed finite media (ordinary or archived broadcast).
        BroadcastKind::Finite | BroadcastKind::ArchivedLive => {}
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

/// Why a URL refresh could not remap the active tracks.
#[derive(Debug)]
pub(crate) enum RefreshError {
    /// The refresh request itself failed (network, playability, auth).
    Resolve(DownloadFailureKind, String),
    /// The refreshed metadata no longer lists a representation the
    /// transfer is using. `client_degraded` is true when the refresh
    /// answered from a different InnerTube client than the active tracks
    /// came from (the fallback chain serves a different itag set), so
    /// the miss is a resolution artifact rather than proof that upstream
    /// dropped the quality.
    RepresentationGone { audio: bool, client_degraded: bool },
}

/// Re-resolve and remap the given itags to fresh URLs (expired tokens,
/// persistent 403s). Same-itag matching keeps the requested quality: the
/// remap only succeeds when the refreshed metadata still lists the
/// exact representation the transfer is appending, so bytes from a
/// different representation are never mixed into a partial file.
pub(crate) async fn re_resolve_tracks(
    api: &Arc<crate::api::InnerTubeSession>,
    video_id: &str,
    current: &ResolvedTracks,
) -> Result<ResolvedTracks, RefreshError> {
    let streams = refresh_player_streams_from_base(api, video_id)
        .await
        .map_err(|e| {
            let (kind, detail) = classify_resolve_error(&e);
            RefreshError::Resolve(kind, detail)
        })?;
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
        return Err(RefreshError::RepresentationGone {
            audio: false,
            client_degraded: streams.playback_ua != current.ua,
        });
    }
    if current.audio.is_some() && audio.is_none() {
        return Err(RefreshError::RepresentationGone {
            audio: true,
            client_degraded: streams.playback_ua != current.ua,
        });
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

pub(crate) fn entry_stem(entry: &Entry) -> String {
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
                TransferOutcome::NeedsReResolve { rejected } => {
                    // Bounded refresh loop. A refresh that lands on a
                    // different InnerTube client (the fallback chain
                    // serves a different itag set) cannot serve the
                    // active representation, so the miss is retried
                    // briefly — the primary client usually recovers —
                    // before the item fails honestly.
                    loop {
                        re_resolves += 1;
                        if re_resolves > MAX_RERESOLVES {
                            let (kind, detail) = if rejected {
                                (
                                    DownloadFailureKind::SourceUnavailable,
                                    "the source kept rejecting the download (HTTP 403)".to_owned(),
                                )
                            } else {
                                (
                                    DownloadFailureKind::Network,
                                    "the download URL could not be refreshed".to_owned(),
                                )
                            };
                            finish_failed(&deps, &entry, kind, detail, true);
                            return;
                        }
                        match re_resolve_tracks(&deps.api, &entry.request.video_id, &tracks).await {
                            Ok(fresh) if fresh.spec(tag).is_some() => {
                                tracks = fresh;
                                *entry.resolved.lock().unwrap_or_else(|e| e.into_inner()) =
                                    Some(tracks.clone());
                                plan = build_file_plan(&entry, &tracks, &deps.downloads_dir());
                                set_item_total(&entry, &tracks);
                                break;
                            }
                            Err(RefreshError::RepresentationGone {
                                client_degraded: true,
                                ..
                            }) => {
                                // Resolution artifact, not proof the
                                // quality is gone: wait briefly and
                                // refresh again (the retry consumes the
                                // same bounded budget counted above).
                                if !sleep_cancellable(&entry, Duration::from_millis(1000)).await {
                                    finish_cancelled(&deps, &entry);
                                    return;
                                }
                            }
                            Err(RefreshError::RepresentationGone { audio, .. }) => {
                                let detail = if audio {
                                    "the downloaded audio track is no longer available upstream"
                                        .to_owned()
                                } else {
                                    "the downloaded quality is no longer available upstream"
                                        .to_owned()
                                };
                                finish_failed(
                                    &deps,
                                    &entry,
                                    DownloadFailureKind::QualityUnavailable,
                                    detail,
                                    false,
                                );
                                return;
                            }
                            Err(RefreshError::Resolve(kind, detail)) => {
                                let retryable = matches!(kind, DownloadFailureKind::Network);
                                finish_failed(&deps, &entry, kind, detail, retryable);
                                return;
                            }
                            Ok(_) => {
                                // Defensive: the refreshed tracks cannot
                                // serve this tag — never append bytes of
                                // another representation.
                                finish_failed(
                                    &deps,
                                    &entry,
                                    DownloadFailureKind::QualityUnavailable,
                                    "the downloaded quality is no longer available upstream"
                                        .to_owned(),
                                    false,
                                );
                                return;
                            }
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
    match finalize_plan(&deps, &entry, &plan, &tracks).await {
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
    tracks: &ResolvedTracks,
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
                    // Both tracks: try an FFmpeg stream-copy merge. The
                    // muxer is selected from the actual track codecs —
                    // MP4 when everything is MP4-compatible, Matroska
                    // otherwise (vp9/opus etc.).
                    let (v_spec, a_spec) = (
                        tracks.video.as_ref().expect("merged export has video"),
                        tracks.audio.as_ref().expect("merged export has audio"),
                    );
                    let (_, muxer) = merge::merged_container_for(&v_spec.codec, &a_spec.codec);
                    set_status(deps, entry, DownloadStatus::Merging);
                    deps.persist_entry(entry);
                    match merge::merge_tracks(&v.final_path, &a.final_path, out, muxer).await {
                        Ok(()) => {
                            // Merged export verified (exists + non-empty)
                            // by `merge_tracks`; the raw hidden tracks were
                            // only intermediates — remove them.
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
