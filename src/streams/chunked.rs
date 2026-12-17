use std::collections::{BTreeMap, HashMap};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant as StdInstant};

use reqwest::{Client, StatusCode};
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::mpv::ffi::{MPV_ERROR_GENERIC, MPV_ERROR_LOADING_FAILED, MpvStreamCbInfo};

use super::net::{
    BufferProfile, MAX_CHUNK_VIDEO, NetMetrics, NetTelemetry, adaptive_chunk_bytes,
    target_ahead_bytes,
};

const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_CHUNK_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RETRY_AFTER_SECS: u64 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamFailure {
    Forbidden,
    Io,
}

#[derive(Clone, Copy)]
struct StreamConfig {
    profile: BufferProfile,
    speed: f64,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            profile: BufferProfile::Balanced,
            speed: 1.0,
        }
    }
}

#[derive(Clone)]
struct StreamSource {
    url: String,
    size: u64,
    is_video: bool,
    bitrate_bps: u64,
    fixed_chunk_bytes: Option<u64>,
    epoch: u64,
}

pub(crate) struct StreamRegistry {
    rt: Handle,
    http: Client,
    ua: Mutex<String>,
    config: Mutex<StreamConfig>,
    metrics: Arc<NetMetrics>,
    next_id: AtomicU64,
    epoch: AtomicU64,
    entries: Mutex<HashMap<String, StreamSource>>,
    last_failure: Mutex<Option<(u64, StreamFailure)>>,
}

impl StreamRegistry {
    pub(crate) fn new(rt: Handle, http: Client, ua: &str) -> Self {
        Self {
            rt,
            http,
            ua: Mutex::new(ua.to_owned()),
            config: Mutex::new(StreamConfig::default()),
            metrics: Arc::new(NetMetrics::default()),
            next_id: AtomicU64::new(1),
            epoch: AtomicU64::new(1),
            entries: Mutex::new(HashMap::new()),
            last_failure: Mutex::new(None),
        }
    }

    pub(crate) fn current_ua(&self) -> String {
        self.ua.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn set_ua(&self, ua: &str) {
        *self.ua.lock().unwrap_or_else(|e| e.into_inner()) = ua.to_owned();
    }

    pub(crate) fn set_buffer_profile(&self, profile: BufferProfile) {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .profile = profile;
    }

    pub(crate) fn buffer_profile(&self) -> BufferProfile {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .profile
    }

    pub(crate) fn set_speed(&self, speed: f64) {
        if speed.is_finite() {
            self.config.lock().unwrap_or_else(|e| e.into_inner()).speed = speed.clamp(0.25, 2.0);
        }
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        self.metrics.paused.store(paused, Ordering::Release);
    }

    pub(crate) fn telemetry(&self) -> NetTelemetry {
        self.metrics.snapshot(self.buffer_profile())
    }

    fn current_config(&self) -> StreamConfig {
        *self.config.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Invalidates all previously registered `ytchunk://` URIs before loading a new stream.
    pub(crate) fn bump_epoch(&self) -> u64 {
        let next = self.epoch.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *self.last_failure.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.metrics.reset_stream_session();
        next
    }

    pub(crate) fn current_epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    pub(crate) fn record_failure(&self, epoch: u64, kind: StreamFailure) {
        if self.epoch.load(Ordering::Acquire) != epoch {
            return;
        }
        let mut slot = self.last_failure.lock().unwrap_or_else(|e| e.into_inner());
        match *slot {
            Some((ep, StreamFailure::Forbidden)) if ep == epoch => {}
            _ => *slot = Some((epoch, kind)),
        }
    }

    pub(crate) fn take_failure(&self, epoch: u64) -> Option<StreamFailure> {
        let mut slot = self.last_failure.lock().unwrap_or_else(|e| e.into_inner());
        match *slot {
            Some((ep, kind)) if ep == epoch => {
                *slot = None;
                Some(kind)
            }
            _ => None,
        }
    }

    pub(crate) fn has_failure(&self, epoch: u64) -> bool {
        let slot = self.last_failure.lock().unwrap_or_else(|e| e.into_inner());
        matches!(*slot, Some((ep, _)) if ep == epoch)
    }

    pub(crate) fn register_media(
        &self,
        url: String,
        size: u64,
        is_video: bool,
        bitrate_bps: u64,
        fixed_chunk_bytes: Option<u64>,
    ) -> String {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let uri = format!("ytchunk://{id}");
        let epoch = self.epoch.load(Ordering::Acquire);
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if entries.len() > 8 {
            let cutoff = id.saturating_sub(4);
            entries.retain(|k, src| {
                src.epoch == epoch
                    && k.strip_prefix("ytchunk://")
                        .and_then(|n| n.parse::<u64>().ok())
                        .is_some_and(|n| n >= cutoff)
            });
        }
        entries.insert(
            uri.clone(),
            StreamSource {
                url,
                size,
                is_video,
                bitrate_bps,
                fixed_chunk_bytes,
                epoch,
            },
        );
        uri
    }

    fn get(&self, uri: &str) -> Option<StreamSource> {
        let epoch = self.epoch.load(Ordering::Acquire);
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(uri)
            .filter(|s| s.epoch == epoch)
            .cloned()
    }
}

fn chunk_bounds(start: u64, size: u64, chunk_bytes: u64) -> Option<(u64, u64)> {
    if start >= size || chunk_bytes == 0 {
        return None;
    }
    let end = start.saturating_add(chunk_bytes).min(size) - 1;
    Some((start, end))
}

fn parse_content_range(header: &str) -> Option<(u64, u64, Option<u64>)> {
    let trimmed = header.trim();
    let (unit, rest) = trimmed.split_once(' ')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (range_part, total_part) = rest.trim().split_once('/')?;
    let total = match total_part.trim() {
        "*" => None,
        n => {
            let parsed = n.parse::<u64>().ok()?;
            if parsed == 0 {
                return None;
            }
            Some(parsed)
        }
    };
    let (s, e) = range_part.trim().split_once('-')?;
    let start = s.trim().parse::<u64>().ok()?;
    let end = e.trim().parse::<u64>().ok()?;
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

fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    let secs = raw.trim().parse::<u64>().ok()?;
    Some(Duration::from_secs(secs.clamp(1, MAX_RETRY_AFTER_SECS)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FetchError {
    Cancelled,
    Fatal(StreamFailure),
    Retryable {
        failure: StreamFailure,
        retry_after: Option<Duration>,
    },
}

impl FetchError {
    fn failure_kind(self) -> Option<StreamFailure> {
        match self {
            Self::Cancelled => None,
            Self::Fatal(f) | Self::Retryable { failure: f, .. } => Some(f),
        }
    }
}

fn is_valid_cdn_label(label: &str, max_len: usize) -> bool {
    !label.is_empty()
        && label.len() <= max_len
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Derives an alternate `*.googlevideo.com` CDN host from `mn`/`fvip` query parameters so stalled
/// range requests can fail over without re-resolving the whole video.
pub(crate) fn alternate_cdn_host(url: &str) -> Option<String> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let (host, path_q) = rest.split_once('/')?;
    if host.contains('@') || host.contains(':') || host.contains('#') {
        return None;
    }
    let (_, query) = path_q.split_once('?')?;
    let query = query.split('#').next().unwrap_or(query);
    if !host.ends_with(".googlevideo.com") {
        return None;
    }
    let mut mn_val = None;
    let mut fvip = None;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "mn" {
                mn_val = Some(v);
            } else if k == "fvip"
                && !v.is_empty()
                && v.len() <= 8
                && v.bytes().all(|b| b.is_ascii_digit())
            {
                fvip = Some(v);
            }
        }
    }
    let mn_raw = mn_val?;
    let decoded = mn_raw.replace("%2C", ",").replace("%2c", ",");
    let mut nodes = decoded.split(',').filter(|s| !s.is_empty());
    let first = nodes.next()?;
    let second = nodes.next()?;
    if first == second || !is_valid_cdn_label(first, 64) || !is_valid_cdn_label(second, 64) {
        return None;
    }
    let current_node = host
        .split_once("---")
        .and_then(|(_, right)| right.strip_suffix(".googlevideo.com"));
    let alt_node = if current_node == Some(first) {
        second
    } else {
        first
    };
    let prefix = fvip.map_or_else(
        || host.split("---").next().unwrap_or("rr5").to_owned(),
        |n| format!("rr{n}"),
    );
    if !is_valid_cdn_label(&prefix, 16) {
        return None;
    }
    Some(format!(
        "https://{prefix}---{alt_node}.googlevideo.com/{path_q}"
    ))
}

#[derive(Clone, Copy)]
struct RangeRequestSpec {
    start: u64,
    end: u64,
    total_size: u64,
    max_chunk_bytes: u64,
}

fn validate_range_headers(
    resp: &reqwest::Response,
    spec: RangeRequestSpec,
) -> Result<usize, FetchError> {
    let retry_after = parse_retry_after(resp.headers());
    let expected_u64 = match resp.status() {
        StatusCode::PARTIAL_CONTENT => {
            let cr_raw = resp
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .ok_or(FetchError::Retryable {
                    failure: StreamFailure::Io,
                    retry_after: None,
                })?;
            let (r_start, r_end, r_total) =
                parse_content_range(cr_raw).ok_or(FetchError::Retryable {
                    failure: StreamFailure::Io,
                    retry_after: None,
                })?;
            if r_start != spec.start
                || r_end > spec.end
                || r_total.is_some_and(|t| t != spec.total_size)
            {
                return Err(FetchError::Retryable {
                    failure: StreamFailure::Io,
                    retry_after: None,
                });
            }
            let len = r_end - r_start + 1;
            if len == 0 || len > spec.max_chunk_bytes {
                return Err(FetchError::Retryable {
                    failure: StreamFailure::Io,
                    retry_after: None,
                });
            }
            len
        }
        StatusCode::OK => {
            if spec.start != 0
                || spec.end.saturating_add(1) != spec.total_size
                || spec.total_size > spec.max_chunk_bytes
            {
                return Err(FetchError::Retryable {
                    failure: StreamFailure::Io,
                    retry_after: None,
                });
            }
            spec.total_size
        }
        StatusCode::RANGE_NOT_SATISFIABLE => return Err(FetchError::Fatal(StreamFailure::Io)),
        status if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN => {
            return Err(FetchError::Fatal(StreamFailure::Forbidden));
        }
        status if status == StatusCode::TOO_MANY_REQUESTS => {
            return Err(FetchError::Retryable {
                failure: StreamFailure::Io,
                retry_after: Some(retry_after.unwrap_or_else(|| Duration::from_secs(1))),
            });
        }
        status if status.is_client_error() => {
            if status == StatusCode::REQUEST_TIMEOUT {
                return Err(FetchError::Retryable {
                    failure: StreamFailure::Io,
                    retry_after,
                });
            }
            return Err(FetchError::Fatal(StreamFailure::Io));
        }
        status if status.is_server_error() => {
            return Err(FetchError::Retryable {
                failure: StreamFailure::Io,
                retry_after,
            });
        }
        _ => {
            return Err(FetchError::Retryable {
                failure: StreamFailure::Io,
                retry_after: None,
            });
        }
    };

    if let Some(cl) = resp.content_length()
        && cl != expected_u64
    {
        return Err(FetchError::Retryable {
            failure: StreamFailure::Io,
            retry_after: None,
        });
    }

    usize::try_from(expected_u64).map_err(|_| FetchError::Fatal(StreamFailure::Io))
}

async fn read_exact_bounded_body(
    mut resp: reqwest::Response,
    expected_len: usize,
    signal: &CancelSignal,
    metrics: Option<&NetMetrics>,
    progress: Option<&AtomicU64>,
) -> Result<Vec<u8>, FetchError> {
    const SLOW_DRIP_WINDOW: Duration = Duration::from_secs(2);
    const SLOW_DRIP_MIN_BYTES: usize = 64 * 1024;
    const PACKET_IDLE_WAIT: Duration = Duration::from_secs(4);
    let mut buf = Vec::with_capacity(expected_len.min(128 * 1024));
    let mut last_rate_check = StdInstant::now();
    let mut bytes_at_check = 0usize;
    loop {
        let notified = signal.notify.notified();
        tokio::pin!(notified);
        if signal.is_canceled() {
            return Err(FetchError::Cancelled);
        }
        let step_wait = IDLE_CHUNK_TIMEOUT.min(PACKET_IDLE_WAIT);
        let chunk = tokio::select! {
            biased;
            () = &mut notified => return Err(FetchError::Cancelled),
            c = tokio::time::timeout(step_wait, resp.chunk()) => c,
        };
        match chunk {
            Ok(Ok(Some(bytes))) => {
                if buf.len().saturating_add(bytes.len()) > expected_len {
                    if crate::diagnostics::trace_enabled() {
                        eprintln!(
                            "[ytchunk] overshoot got={} > expected={expected_len}",
                            buf.len() + bytes.len()
                        );
                    }
                    return Err(FetchError::Retryable {
                        failure: StreamFailure::Io,
                        retry_after: None,
                    });
                }
                let n = bytes.len() as u64;
                buf.extend_from_slice(&bytes);
                if let Some(p) = progress {
                    p.fetch_add(n, Ordering::Relaxed);
                }
                if let Some(m) = metrics {
                    m.record_payload_bytes(n);
                }
                if expected_len >= SLOW_DRIP_MIN_BYTES
                    && last_rate_check.elapsed() >= SLOW_DRIP_WINDOW
                {
                    let delta = buf.len().saturating_sub(bytes_at_check);
                    let remaining = expected_len.saturating_sub(buf.len());
                    if remaining > 32 * 1024 && delta < SLOW_DRIP_MIN_BYTES {
                        if crate::diagnostics::trace_enabled() {
                            eprintln!(
                                "[ytchunk] slow-drip stall ({delta} B in 2s, {}/{expected_len} B) — rotating socket",
                                buf.len()
                            );
                        }
                        return Err(FetchError::Retryable {
                            failure: StreamFailure::Io,
                            retry_after: None,
                        });
                    }
                    last_rate_check = StdInstant::now();
                    bytes_at_check = buf.len();
                }
            }
            Ok(Ok(None)) => break,
            Ok(Err(e)) => {
                if crate::diagnostics::trace_enabled() {
                    eprintln!(
                        "[ytchunk] stream err after {}/{expected_len} bytes: {}",
                        buf.len(),
                        e.without_url()
                    );
                }
                return Err(FetchError::Retryable {
                    failure: StreamFailure::Io,
                    retry_after: None,
                });
            }
            Err(_) => {
                if crate::diagnostics::trace_enabled() {
                    eprintln!(
                        "[ytchunk] chunk idle deadline exceeded after {}/{expected_len} bytes",
                        buf.len()
                    );
                }
                return Err(FetchError::Retryable {
                    failure: StreamFailure::Io,
                    retry_after: None,
                });
            }
        }
    }
    if buf.len() != expected_len || buf.is_empty() {
        if crate::diagnostics::trace_enabled() {
            eprintln!(
                "[ytchunk] truncated eof got={} != expected={expected_len}",
                buf.len()
            );
        }
        return Err(FetchError::Retryable {
            failure: StreamFailure::Io,
            retry_after: None,
        });
    }
    Ok(buf)
}

struct TransferGuard<'a>(&'a NetMetrics);

impl Drop for TransferGuard<'_> {
    fn drop(&mut self) {
        self.0.end_transfer();
    }
}

#[allow(clippy::too_many_arguments)]
async fn fetch_range_once(
    http: &Client,
    ua: &str,
    url: &str,
    spec: RangeRequestSpec,
    signal: &CancelSignal,
    metrics: Option<&NetMetrics>,
    progress: Option<&AtomicU64>,
    force_close: bool,
) -> Result<Vec<u8>, FetchError> {
    let range = format!("bytes={}-{}", spec.start, spec.end);
    let notified = signal.notify.notified();
    tokio::pin!(notified);
    if signal.is_canceled() {
        return Err(FetchError::Cancelled);
    }

    let t0 = StdInstant::now();
    let _transfer_guard = metrics.map(|m| {
        m.begin_transfer();
        TransferGuard(m)
    });

    let mut req = http
        .get(url)
        .header("User-Agent", ua)
        .header("Range", &range);
    if force_close {
        req = req.header("Connection", "close");
    }
    let header_wait = HEADER_TIMEOUT.min(Duration::from_secs(6));
    let resp_res = tokio::select! {
        biased;
        () = &mut notified => Err(FetchError::Cancelled),
        r = tokio::time::timeout_at(Instant::now() + header_wait, req.send()) => match r {
            Ok(Ok(resp)) => Ok(resp),
            Ok(Err(_)) | Err(_) => Err(FetchError::Retryable {
                failure: StreamFailure::Io,
                retry_after: None,
            }),
        }
    };

    let resp = match resp_res {
        Ok(r) => {
            if let Some(m) = metrics {
                m.record_ttfb(t0.elapsed());
            }
            r
        }
        Err(e) => return Err(e),
    };

    let expected_len = match validate_range_headers(&resp, spec) {
        Ok(n) => n,
        Err(e) => {
            if crate::diagnostics::trace_enabled() {
                let cr = resp
                    .headers()
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("<none>");
                eprintln!(
                    "[ytchunk] rejected bytes={}-{}/{} status={} content-range={cr} cl={:?} -> {e:?}",
                    spec.start,
                    spec.end,
                    spec.total_size,
                    resp.status(),
                    resp.content_length()
                );
            }
            return Err(e);
        }
    };

    read_exact_bounded_body(resp, expected_len, signal, metrics, progress).await
}

async fn fetch_range_chunk(
    http: Client,
    ua: String,
    url: String,
    spec: RangeRequestSpec,
    signal: Arc<CancelSignal>,
    metrics: Option<Arc<NetMetrics>>,
    progress: Option<Arc<AtomicU64>>,
) -> Result<Vec<u8>, FetchError> {
    let mut active_url = url;
    let mut switched_host = false;
    let mut last_err = FetchError::Retryable {
        failure: StreamFailure::Io,
        retry_after: None,
    };
    for attempt in 0..3u64 {
        match fetch_range_once(
            &http,
            &ua,
            &active_url,
            spec,
            &signal,
            metrics.as_deref(),
            progress.as_deref(),
            attempt > 0,
        )
        .await
        {
            Ok(bytes) => return Ok(bytes),
            Err(FetchError::Fatal(StreamFailure::Forbidden)) => {
                if !switched_host && let Some(alt) = alternate_cdn_host(&active_url) {
                    if let Some(m) = &metrics {
                        m.retry_count.fetch_add(1, Ordering::Relaxed);
                    }
                    active_url = alt;
                    switched_host = true;
                    continue;
                }
                return Err(FetchError::Fatal(StreamFailure::Forbidden));
            }
            Err(e @ (FetchError::Cancelled | FetchError::Fatal(_))) => return Err(e),
            Err(
                e @ FetchError::Retryable {
                    failure: _,
                    retry_after,
                },
            ) => {
                last_err = e;
                if attempt == 2 {
                    break;
                }
                if let Some(m) = &metrics {
                    m.retry_count.fetch_add(1, Ordering::Relaxed);
                }
                if !switched_host && let Some(alt) = alternate_cdn_host(&active_url) {
                    active_url = alt;
                    switched_host = true;
                }
                let notified = signal.notify.notified();
                tokio::pin!(notified);
                if signal.is_canceled() {
                    return Err(FetchError::Cancelled);
                }
                let delay =
                    retry_after.unwrap_or_else(|| Duration::from_millis(120 * (attempt + 1)));
                tokio::select! {
                    biased;
                    () = &mut notified => return Err(FetchError::Cancelled),
                    () = tokio::time::sleep(delay) => {}
                }
            }
        }
    }
    Err(last_err)
}

struct CancelSignal {
    canceled: AtomicBool,
    notify: Notify,
}

impl CancelSignal {
    fn new() -> Self {
        Self {
            canceled: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }

    fn cancel(&self) {
        self.canceled.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }

    fn is_canceled(&self) -> bool {
        self.canceled.load(Ordering::Acquire)
    }
}

struct CachedChunk {
    data: Arc<[u8]>,
    last_used: u64,
    consumed_up_to: usize,
}

struct InFlightRange {
    start: u64,
    end: u64,
    signal: Arc<CancelSignal>,
    notify: Notify,
    fetched_bytes: Arc<AtomicU64>,
    discard_accounted: AtomicBool,
    result: Mutex<Option<Result<Arc<[u8]>, FetchError>>>,
    abort: Mutex<Option<JoinHandle<()>>>,
}

impl InFlightRange {
    fn abort_and_account(&self, metrics: &NetMetrics) {
        self.signal.cancel();
        if let Some(h) = self.abort.lock().unwrap_or_else(|e| e.into_inner()).take() {
            h.abort();
        }
        if !self.discard_accounted.swap(true, Ordering::AcqRel) {
            let wasted = self.fetched_bytes.load(Ordering::Relaxed);
            if wasted > 0 {
                metrics.discarded_bytes.fetch_add(wasted, Ordering::Relaxed);
            }
        }
        self.notify.notify_waiters();
    }
}

struct ChunkStore {
    is_video: bool,
    chunks: BTreeMap<u64, CachedChunk>,
    in_flight: BTreeMap<u64, Arc<InFlightRange>>,
    cached_bytes: u64,
    lru_seq: u64,
    last_cursor: u64,
}

impl ChunkStore {
    fn new(is_video: bool) -> Self {
        Self {
            is_video,
            chunks: BTreeMap::new(),
            in_flight: BTreeMap::new(),
            cached_bytes: 0,
            lru_seq: 0,
            last_cursor: 0,
        }
    }

    fn sync_buf_metric(&self, metrics: &NetMetrics) {
        if self.is_video {
            metrics
                .video_buf_bytes
                .store(self.cached_bytes, Ordering::Relaxed);
        } else {
            metrics
                .audio_buf_bytes
                .store(self.cached_bytes, Ordering::Relaxed);
        }
        metrics
            .pending_requests
            .store(self.in_flight.len() as u32, Ordering::Relaxed);
    }

    fn lookup_cached(&mut self, pos: u64, read_len: usize) -> Option<(Arc<[u8]>, usize)> {
        let (&start, _) = self.chunks.range(..=pos).next_back()?;
        let chunk = self.chunks.get_mut(&start)?;
        let off_u64 = pos - start;
        let off = usize::try_from(off_u64).ok()?;
        if off >= chunk.data.len() {
            return None;
        }
        self.lru_seq = self.lru_seq.wrapping_add(1);
        chunk.last_used = self.lru_seq;
        let advance = read_len.min(chunk.data.len() - off);
        chunk.consumed_up_to = chunk.consumed_up_to.max(off + advance);
        Some((Arc::clone(&chunk.data), off))
    }

    fn find_inflight_covering(&self, pos: u64) -> Option<Arc<InFlightRange>> {
        if let Some((&_, task)) = self.in_flight.range(..=pos).next_back()
            && pos >= task.start
            && pos <= task.end
        {
            return Some(Arc::clone(task));
        }
        None
    }

    fn non_overlapping_limit(&self, pos: u64, size: u64) -> u64 {
        let mut limit = size;
        let next_pos = pos.saturating_add(1);
        if let Some((&c_start, _)) = self.chunks.range(next_pos..).next() {
            limit = limit.min(c_start);
        }
        if let Some((&f_start, _)) = self.in_flight.range(next_pos..).next() {
            limit = limit.min(f_start);
        }
        limit
    }

    fn next_missing_pos(&self, from: u64, horizon: u64) -> Option<u64> {
        let mut p = from;
        while p < horizon {
            if let Some((&s, c)) = self.chunks.range(..=p).next_back() {
                let end = s.saturating_add(c.data.len() as u64);
                if p < end {
                    p = end;
                    continue;
                }
            }
            if let Some((_, t)) = self.in_flight.range(..=p).next_back()
                && p <= t.end
            {
                p = t.end.saturating_add(1);
                continue;
            }
            return Some(p);
        }
        None
    }

    fn evict_to_budget(
        &mut self,
        cursor: u64,
        profile: BufferProfile,
        ahead_limit: u64,
        metrics: &NetMetrics,
    ) {
        let budgets = profile.budgets();
        let cap = if self.is_video {
            budgets.video_cache_bytes
        } else {
            budgets.audio_cache_bytes
        };
        let keep_start = cursor.saturating_sub(budgets.back_cache_bytes);
        let keep_end = cursor.saturating_add(ahead_limit.max(MAX_CHUNK_VIDEO));

        while self.cached_bytes > cap && self.chunks.len() > 1 {
            // 1) Prefer evicting oldest LRU outside [keep_start, keep_end].
            let victim = self
                .chunks
                .iter()
                .filter(|&(&s, c)| {
                    let e = s.saturating_add(c.data.len() as u64);
                    e <= keep_start || s >= keep_end
                })
                .min_by_key(|(_, c)| c.last_used)
                .map(|(&s, _)| s)
                .or_else(|| {
                    // 2) Otherwise evict oldest LRU not containing `cursor`.
                    self.chunks
                        .iter()
                        .filter(|&(&s, c)| {
                            let e = s.saturating_add(c.data.len() as u64);
                            !(s <= cursor && cursor < e)
                        })
                        .min_by_key(|(_, c)| c.last_used)
                        .map(|(&s, _)| s)
                });
            let Some(k) = victim else {
                break;
            };
            if let Some(removed) = self.chunks.remove(&k) {
                self.cached_bytes = self.cached_bytes.saturating_sub(removed.data.len() as u64);
                let unread = removed.data.len().saturating_sub(removed.consumed_up_to);
                if unread > 0 {
                    metrics
                        .discarded_bytes
                        .fetch_add(unread as u64, Ordering::Relaxed);
                }
            }
        }
        self.sync_buf_metric(metrics);
    }

    fn drain_on_close(&mut self, metrics: &NetMetrics) {
        for (_, t) in std::mem::take(&mut self.in_flight) {
            t.abort_and_account(metrics);
        }
        for (_, c) in std::mem::take(&mut self.chunks) {
            let unread = c.data.len().saturating_sub(c.consumed_up_to);
            if unread > 0 {
                metrics
                    .discarded_bytes
                    .fetch_add(unread as u64, Ordering::Relaxed);
            }
        }
        self.cached_bytes = 0;
        self.sync_buf_metric(metrics);
    }
}

struct StreamShared {
    reg: Arc<StreamRegistry>,
    url: String,
    size: u64,
    is_video: bool,
    bitrate_bps: u64,
    fixed_chunk_bytes: Option<u64>,
    epoch: u64,
    stream_cancel: Arc<CancelSignal>,
    forbidden_latched: AtomicBool,
    store: Mutex<ChunkStore>,
}

impl StreamShared {
    fn spawn_range(
        self: &Arc<Self>,
        start: u64,
        want_bytes: u64,
        is_urgent: bool,
    ) -> Arc<InFlightRange> {
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = store.find_inflight_covering(start) {
            return existing;
        }
        let max_limit = store.non_overlapping_limit(start, self.size);
        let (s, e) = chunk_bounds(start, max_limit, want_bytes).unwrap_or((start, start));
        let len_bytes = e.saturating_sub(s).saturating_add(1);
        if self.is_video {
            self.reg
                .metrics
                .last_video_chunk_bytes
                .store(len_bytes, Ordering::Relaxed);
        } else {
            self.reg
                .metrics
                .last_audio_chunk_bytes
                .store(len_bytes, Ordering::Relaxed);
        }

        let task_signal = Arc::new(CancelSignal::new());
        let fetched_bytes = Arc::new(AtomicU64::new(0));
        let task = Arc::new(InFlightRange {
            start: s,
            end: e,
            signal: Arc::clone(&task_signal),
            notify: Notify::new(),
            fetched_bytes: Arc::clone(&fetched_bytes),
            discard_accounted: AtomicBool::new(false),
            result: Mutex::new(None),
            abort: Mutex::new(None),
        });
        store.in_flight.insert(s, Arc::clone(&task));
        store.sync_buf_metric(&self.reg.metrics);

        let spec = RangeRequestSpec {
            start: s,
            end: e,
            total_size: self.size,
            max_chunk_bytes: len_bytes,
        };
        let shared = Arc::clone(self);
        let task_ref = Arc::clone(&task);
        let stream_sig = Arc::clone(&self.stream_cancel);
        let http = self.reg.http.clone();
        let ua = self.reg.current_ua();
        let url = self.url.clone();
        let metrics = Arc::clone(&self.reg.metrics);

        let jh = self.reg.rt.spawn(async move {
            let fut = fetch_range_chunk(
                http,
                ua,
                url,
                spec,
                Arc::clone(&task_signal),
                Some(metrics),
                Some(fetched_bytes),
            );
            let stream_notified = stream_sig.notify.notified();
            tokio::pin!(stream_notified);
            let outcome = tokio::select! {
                biased;
                () = &mut stream_notified => Err(FetchError::Cancelled),
                res = fut => res,
            };
            let converted: Result<Arc<[u8]>, FetchError> = outcome.map(Arc::from);
            {
                let mut g = shared.store.lock().unwrap_or_else(|e| e.into_inner());
                g.in_flight.remove(&s);
                if let Ok(ref data) = converted {
                    g.lru_seq = g.lru_seq.wrapping_add(1);
                    let seq = g.lru_seq;
                    g.cached_bytes = g.cached_bytes.saturating_add(data.len() as u64);
                    g.chunks.insert(
                        s,
                        CachedChunk {
                            data: Arc::clone(data),
                            last_used: seq,
                            consumed_up_to: 0,
                        },
                    );
                    let cfg = shared.reg.current_config();
                    let paused = shared.reg.metrics.paused.load(Ordering::Acquire);
                    let ahead = target_ahead_bytes(
                        shared.is_video,
                        cfg.profile,
                        shared.bitrate_bps,
                        cfg.speed,
                        paused,
                        shared.size,
                        g.last_cursor,
                    );
                    let cursor = g.last_cursor;
                    g.evict_to_budget(cursor, cfg.profile, ahead, &shared.reg.metrics);
                } else {
                    g.sync_buf_metric(&shared.reg.metrics);
                }
            }
            if let Err(FetchError::Fatal(StreamFailure::Forbidden)) = &converted {
                shared
                    .reg
                    .record_failure(shared.epoch, StreamFailure::Forbidden);
                shared.forbidden_latched.store(true, Ordering::Release);
                shared.stream_cancel.cancel();
            }
            *task_ref.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(converted);
            task_ref.notify.notify_waiters();
            if !is_urgent
                && !shared.stream_cancel.is_canceled()
                && !shared.forbidden_latched.load(Ordering::Acquire)
            {
                shared.schedule_ahead(None);
            }
        });
        *task.abort.lock().unwrap_or_else(|e| e.into_inner()) = Some(jh);
        task
    }

    fn schedule_ahead(self: &Arc<Self>, override_seq: Option<u32>) {
        if self.stream_cancel.is_canceled() || self.forbidden_latched.load(Ordering::Acquire) {
            return;
        }
        let cfg = self.reg.current_config();
        let paused = self.reg.metrics.paused.load(Ordering::Acquire);
        let (est_bps, rtt_ms) = self.reg.metrics.estimated_bps_and_rtt();
        let budgets = cfg.profile.budgets();
        let max_workers = if self.is_video {
            budgets.max_video_workers
        } else {
            1
        };

        let mut spawns = Vec::new();
        {
            let store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let cursor = store.last_cursor;
            let ahead = target_ahead_bytes(
                self.is_video,
                cfg.profile,
                self.bitrate_bps,
                cfg.speed,
                paused,
                self.size,
                cursor,
            );
            if ahead == 0 {
                return;
            }
            let horizon = cursor.saturating_add(ahead).min(self.size);
            let mut active = store.in_flight.len();
            let mut scan = cursor;
            let mut seq = override_seq.unwrap_or(2);
            while active < max_workers && scan < horizon {
                let Some(gap_start) = store.next_missing_pos(scan, horizon) else {
                    break;
                };
                let max_limit = store.non_overlapping_limit(gap_start, self.size);
                let mut want = adaptive_chunk_bytes(
                    self.is_video,
                    cfg.profile,
                    est_bps,
                    rtt_ms,
                    self.bitrate_bps,
                    cfg.speed,
                    false,
                    seq,
                );
                if let Some(fixed) = self.fixed_chunk_bytes {
                    want = want.min(fixed);
                }
                let avail = max_limit.saturating_sub(gap_start);
                if avail == 0 {
                    scan = gap_start.saturating_add(1);
                    continue;
                }
                let actual = want.min(avail);
                spawns.push((gap_start, actual));
                scan = gap_start.saturating_add(actual);
                active += 1;
                seq = seq.saturating_add(1);
            }
        }
        for (start, len) in spawns {
            // Avoid double-spawning if another thread grabbed the start concurrently.
            let already = {
                let store = self.store.lock().unwrap_or_else(|e| e.into_inner());
                store.find_inflight_covering(start).is_some()
            };
            if !already {
                let _ = self.spawn_range(start, len, false);
            }
        }
    }
}

struct ChunkReader {
    shared: Arc<StreamShared>,
    pos: u64,
    recent_seek: bool,
    sequential_chunks: u32,
}

impl Drop for ChunkReader {
    fn drop(&mut self) {
        self.shared.stream_cancel.cancel();
        let mut store = self.shared.store.lock().unwrap_or_else(|e| e.into_inner());
        store.drain_on_close(&self.shared.reg.metrics);
    }
}

struct ChunkCookie {
    cancel: Arc<CancelSignal>,
    size: i64,
    reader: Mutex<ChunkReader>,
}

impl ChunkReader {
    fn seek(&mut self, offset: i64) -> i64 {
        if offset < 0 {
            return i64::from(MPV_ERROR_GENERIC);
        }
        let new_pos = (offset as u64).min(self.shared.size);
        let old_pos = self.pos;
        self.pos = new_pos;

        if new_pos != old_pos {
            let jumped_far = new_pos < old_pos.saturating_sub(256 * 1024)
                || new_pos > old_pos.saturating_add(2 * 1024 * 1024);
            let cfg = self.shared.reg.current_config();
            let budgets = cfg.profile.budgets();
            let mut store = self.shared.store.lock().unwrap_or_else(|e| e.into_inner());
            store.last_cursor = new_pos;
            if jumped_far {
                self.recent_seek = true;
                self.sequential_chunks = 0;
                let keep_back = new_pos.saturating_sub(256 * 1024);
                let keep_ahead = new_pos.saturating_add(budgets.video_ahead_cap);
                let obsolete: Vec<u64> = store
                    .in_flight
                    .iter()
                    .filter(|(_, t)| {
                        !(t.start <= new_pos && new_pos <= t.end)
                            && (t.end < keep_back || t.start > keep_ahead)
                    })
                    .map(|(&s, _)| s)
                    .collect();
                for k in obsolete {
                    if let Some(t) = store.in_flight.remove(&k) {
                        t.abort_and_account(&self.shared.reg.metrics);
                    }
                }
                store.sync_buf_metric(&self.shared.reg.metrics);
            }
        }
        i64::try_from(self.pos).unwrap_or(i64::from(MPV_ERROR_GENERIC))
    }

    fn read_bytes(&mut self, dst: &mut [u8]) -> i64 {
        if dst.is_empty() || self.pos >= self.shared.size {
            return 0;
        }
        let pos = self.pos;
        if self.shared.stream_cancel.is_canceled() {
            return -1;
        }

        // 1) Fast cached hit path (no async / no HTTP).
        let cached = {
            let mut store = self.shared.store.lock().unwrap_or_else(|e| e.into_inner());
            store.last_cursor = pos;
            store.lookup_cached(pos, dst.len())
        };
        if let Some((data, off)) = cached {
            self.shared
                .reg
                .metrics
                .cache_hits
                .fetch_add(1, Ordering::Relaxed);
            self.recent_seek = false;
            let avail = data.len().saturating_sub(off);
            let n = dst.len().min(avail).min(isize::MAX as usize);
            dst[..n].copy_from_slice(&data[off..off + n]);
            self.pos += n as u64;
            self.shared
                .reg
                .metrics
                .consumed_bytes
                .fetch_add(n as u64, Ordering::Relaxed);
            self.shared
                .schedule_ahead(Some(self.sequential_chunks.max(1)));
            return n as i64;
        }

        self.shared
            .reg
            .metrics
            .cache_misses
            .fetch_add(1, Ordering::Relaxed);
        if self.shared.forbidden_latched.load(Ordering::Acquire) {
            return -1;
        }

        // 2) Join existing in-flight chunk if covering `pos`, else spawn urgent non-overlapping chunk.
        let task = {
            let existing = {
                let store = self.shared.store.lock().unwrap_or_else(|e| e.into_inner());
                store.find_inflight_covering(pos)
            };
            match existing {
                Some(t) => t,
                None => {
                    let cfg = self.shared.reg.current_config();
                    let (est_bps, rtt_ms) = self.shared.reg.metrics.estimated_bps_and_rtt();
                    let mut want = adaptive_chunk_bytes(
                        self.shared.is_video,
                        cfg.profile,
                        est_bps,
                        rtt_ms,
                        self.shared.bitrate_bps,
                        cfg.speed,
                        self.recent_seek,
                        self.sequential_chunks,
                    );
                    if let Some(fixed) = self.shared.fixed_chunk_bytes {
                        want = want.min(fixed);
                    }
                    self.shared.spawn_range(pos, want, true)
                }
            }
        };

        let result = self.shared.reg.rt.block_on(async {
            loop {
                if let Some(res) = task
                    .result
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .cloned()
                {
                    return res;
                }
                if self.shared.stream_cancel.is_canceled() || task.signal.is_canceled() {
                    return Err(FetchError::Cancelled);
                }
                let t_notified = task.notify.notified();
                let s_notified = self.shared.stream_cancel.notify.notified();
                tokio::pin!(t_notified);
                tokio::pin!(s_notified);
                tokio::select! {
                    biased;
                    () = &mut s_notified => return Err(FetchError::Cancelled),
                    () = &mut t_notified => {}
                }
            }
        });

        let data = match result {
            Ok(d) => d,
            Err(fe) => {
                if let Some(kind) = fe.failure_kind() {
                    self.shared.reg.record_failure(self.shared.epoch, kind);
                    if kind == StreamFailure::Forbidden {
                        self.shared.forbidden_latched.store(true, Ordering::Release);
                        self.shared.stream_cancel.cancel();
                    }
                }
                return -1;
            }
        };

        let off = pos.saturating_sub(task.start) as usize;
        if off >= data.len() {
            return -1;
        }
        let n = dst.len().min(data.len() - off).min(isize::MAX as usize);
        dst[..n].copy_from_slice(&data[off..off + n]);
        {
            let mut store = self.shared.store.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(c) = store.chunks.get_mut(&task.start) {
                c.consumed_up_to = c.consumed_up_to.max(off + n);
            }
            store.last_cursor = pos + n as u64;
        }
        self.pos += n as u64;
        self.recent_seek = false;
        self.sequential_chunks = self.sequential_chunks.saturating_add(1);
        self.shared
            .reg
            .metrics
            .consumed_bytes
            .fetch_add(n as u64, Ordering::Relaxed);
        self.shared.schedule_ahead(Some(self.sequential_chunks));
        n as i64
    }
}

/// # Safety
/// Must be called by libmpv according to the `stream_cb` C ABI with valid `user_data`,
/// NUL-terminated `uri`, and writable `info`.
pub(crate) unsafe extern "C" fn ytchunk_open(
    user_data: *mut c_void,
    uri: *mut c_char,
    info: *mut MpvStreamCbInfo,
) -> c_int {
    catch_unwind(AssertUnwindSafe(|| {
        if user_data.is_null() || uri.is_null() || info.is_null() {
            return MPV_ERROR_LOADING_FAILED;
        }
        // SAFETY: `user_data` points to an `Arc<StreamRegistry>` leaked for the life of `mpv`.
        let reg = unsafe { Arc::clone(&*(user_data as *const Arc<StreamRegistry>)) };
        // SAFETY: `uri` is a NUL-terminated string owned by libmpv for this call.
        let uri_str = unsafe { CStr::from_ptr(uri) }.to_string_lossy();
        let Some(src) = reg.get(&uri_str) else {
            return MPV_ERROR_LOADING_FAILED;
        };
        let Ok(size_i64) = i64::try_from(src.size) else {
            return MPV_ERROR_LOADING_FAILED;
        };
        let scheme_ok = !src.url.chars().any(|c| c.is_control() || c.is_whitespace())
            && reqwest::Url::parse(&src.url).is_ok_and(|u| {
                (u.scheme() == "https" || (cfg!(test) && u.scheme() == "http"))
                    && u.host_str().is_some()
                    && u.username().is_empty()
                    && u.password().is_none()
            });
        if src.size == 0 || !scheme_ok {
            return MPV_ERROR_LOADING_FAILED;
        }
        let cancel = Arc::new(CancelSignal::new());
        let shared = Arc::new(StreamShared {
            reg,
            url: src.url,
            size: src.size,
            is_video: src.is_video,
            bitrate_bps: src.bitrate_bps,
            fixed_chunk_bytes: src.fixed_chunk_bytes,
            epoch: src.epoch,
            stream_cancel: Arc::clone(&cancel),
            forbidden_latched: AtomicBool::new(false),
            store: Mutex::new(ChunkStore::new(src.is_video)),
        });
        let cookie = Box::new(ChunkCookie {
            cancel,
            size: size_i64,
            reader: Mutex::new(ChunkReader {
                shared,
                pos: 0,
                recent_seek: false,
                sequential_chunks: 0,
            }),
        });
        // SAFETY: `info` is valid output storage provided by libmpv; ownership of `cookie` moves
        // to libmpv until `ytchunk_close` frees it.
        unsafe {
            *info = MpvStreamCbInfo {
                cookie: Box::into_raw(cookie).cast(),
                read_fn: Some(ytchunk_read),
                seek_fn: Some(ytchunk_seek),
                size_fn: Some(ytchunk_size),
                close_fn: Some(ytchunk_close),
                cancel_fn: Some(ytchunk_cancel),
            };
        }
        0
    }))
    .unwrap_or(MPV_ERROR_LOADING_FAILED)
}

/// # Safety
/// `cookie` must be a live `ChunkCookie` pointer from `ytchunk_open` and `buf` writable for `nbytes`.
unsafe extern "C" fn ytchunk_read(cookie: *mut c_void, buf: *mut c_char, nbytes: u64) -> i64 {
    catch_unwind(AssertUnwindSafe(|| {
        if cookie.is_null() {
            return -1;
        }
        if nbytes == 0 {
            return 0;
        }
        if buf.is_null() {
            return -1;
        }
        let len = usize::try_from(nbytes)
            .unwrap_or(usize::MAX)
            .min(isize::MAX as usize);
        // SAFETY: Only shared `&ChunkCookie` is created; internal state uses `Mutex<ChunkReader>`
        // while `cancel_fn` only touches `ChunkCookie::cancel` lock-free.
        let ck = unsafe { &*(cookie as *const ChunkCookie) };
        let mut reader = ck.reader.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: `buf` is valid for `len` bytes per libmpv `read_fn` contract and `len <= isize::MAX`.
        let slice = unsafe { std::slice::from_raw_parts_mut(buf.cast::<u8>(), len) };
        reader.read_bytes(slice)
    }))
    .unwrap_or(-1)
}

/// # Safety
/// `cookie` must be a live `ChunkCookie` pointer from `ytchunk_open`.
unsafe extern "C" fn ytchunk_seek(cookie: *mut c_void, offset: i64) -> i64 {
    catch_unwind(AssertUnwindSafe(|| {
        if cookie.is_null() || offset < 0 {
            return i64::from(MPV_ERROR_GENERIC);
        }
        // SAFETY: Shared reference only; serialized with `read_bytes` via `Mutex<ChunkReader>`.
        let ck = unsafe { &*(cookie as *const ChunkCookie) };
        let mut reader = ck.reader.lock().unwrap_or_else(|e| e.into_inner());
        reader.seek(offset)
    }))
    .unwrap_or(i64::from(MPV_ERROR_GENERIC))
}

/// # Safety
/// `cookie` must be a live `ChunkCookie` pointer from `ytchunk_open`.
unsafe extern "C" fn ytchunk_size(cookie: *mut c_void) -> i64 {
    catch_unwind(AssertUnwindSafe(|| {
        if cookie.is_null() {
            return i64::from(MPV_ERROR_GENERIC);
        }
        // SAFETY: `ChunkCookie::size` is immutable for the lifetime of the cookie.
        let ck = unsafe { &*(cookie as *const ChunkCookie) };
        ck.size
    }))
    .unwrap_or(i64::from(MPV_ERROR_GENERIC))
}

/// # Safety
/// `cookie` must be a live `ChunkCookie` pointer from `ytchunk_open`. May run concurrently with `read_fn`.
unsafe extern "C" fn ytchunk_cancel(cookie: *mut c_void) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if cookie.is_null() {
            return;
        }
        // SAFETY: Creates only shared `&ChunkCookie` and sets lock-free `CancelSignal`; no mutex
        // lock or `&mut ChunkReader` aliasing occurs.
        let ck = unsafe { &*(cookie as *const ChunkCookie) };
        ck.cancel.cancel();
    }));
}

/// # Safety
/// `cookie` must be a live `ChunkCookie` pointer from `ytchunk_open`; never dereferenced again after return.
unsafe extern "C" fn ytchunk_close(cookie: *mut c_void) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if cookie.is_null() {
            return;
        }
        // SAFETY: Reclaims exclusive `Box<ChunkCookie>` ownership released in `ytchunk_open`.
        let ck = unsafe { Box::from_raw(cookie as *mut ChunkCookie) };
        ck.cancel.cancel();
    }));
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;
    use std::sync::atomic::AtomicUsize;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    fn test_runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    }

    fn test_client() -> Client {
        crate::api::build_http_client()
    }

    async fn spawn_mock_http<F, Fut>(handler: F) -> (String, JoinHandle<()>)
    where
        F: Fn(String) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Vec<u8>> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}/video.mp4");
        let handler = Arc::new(handler);
        let task = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 4096];
                    let Ok(n) = sock.read(&mut req_buf).await else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&req_buf[..n]).into_owned();
                    let reply = handler(req).await;
                    let _ = sock.write_all(&reply).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        (url, task)
    }

    #[test]
    fn chunk_bounds_splits_and_clamps_to_stream_end() {
        let chunk = 2 * 1024 * 1024;
        assert_eq!(chunk_bounds(0, 5_000_000, chunk), Some((0, chunk - 1)));
        assert_eq!(
            chunk_bounds(chunk, 5_000_000, chunk),
            Some((chunk, chunk * 2 - 1))
        );
        assert_eq!(
            chunk_bounds(chunk * 2, 5_000_000, chunk),
            Some((chunk * 2, 4_999_999))
        );
        assert_eq!(chunk_bounds(5_000_000, 5_000_000, chunk), None);
    }

    #[test]
    fn parses_content_range_strictly() {
        assert_eq!(
            parse_content_range("bytes 0-99/1000"),
            Some((0, 99, Some(1000)))
        );
        assert_eq!(parse_content_range("BYTES 10-19/*"), Some((10, 19, None)));
        assert_eq!(parse_content_range("bytes */1000"), None);
        assert_eq!(parse_content_range("bytes 50-10/1000"), None);
        assert_eq!(parse_content_range("bytes 0-1000/1000"), None);
        assert_eq!(parse_content_range("items 0-10/20"), None);
    }

    #[test]
    fn fetches_valid_206_and_handles_seek_across_chunks() {
        let rt = test_runtime();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let payload: Vec<u8> = (0u8..=255).cycle().take(10_000).collect();
        let body = Arc::new(payload.clone());
        let (url, server) = rt.block_on(spawn_mock_http(move |req| {
            let body = Arc::clone(&body);
            let hits_srv = Arc::clone(&hits_srv);
            async move {
                hits_srv.fetch_add(1, Ordering::Relaxed);
                let range_line = req
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                    .unwrap();
                let (s, e) = range_line
                    .split("bytes=")
                    .nth(1)
                    .unwrap()
                    .trim()
                    .split_once('-')
                    .unwrap();
                let start: usize = s.parse().unwrap();
                let end: usize = e.parse::<usize>().unwrap().min(body.len() - 1);
                let slice = &body[start..=end];
                let mut hdr = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len(),
                    slice.len()
                )
                .into_bytes();
                hdr.extend_from_slice(slice);
                hdr
            }
        }));

        let reg = Arc::new(StreamRegistry::new(
            rt.handle().clone(),
            test_client(),
            "test-ua",
        ));
        let uri = reg.register_media(url, payload.len() as u64, true, 1_000_000, Some(4096));
        let c_uri = CString::new(uri).unwrap();
        let reg_ptr = Box::into_raw(Box::new(Arc::clone(&reg)));
        let mut info = MpvStreamCbInfo {
            cookie: std::ptr::null_mut(),
            read_fn: None,
            seek_fn: None,
            size_fn: None,
            close_fn: None,
            cancel_fn: None,
        };
        let rc = unsafe { ytchunk_open(reg_ptr.cast(), c_uri.as_ptr().cast_mut(), &raw mut info) };
        assert_eq!(rc, 0);
        assert_eq!(unsafe { ytchunk_size(info.cookie) }, payload.len() as i64);

        let mut got = Vec::new();
        let mut buf = [0i8; 1500];
        loop {
            let n = unsafe { ytchunk_read(info.cookie, buf.as_mut_ptr(), buf.len() as u64) };
            assert!(n >= 0);
            if n == 0 {
                break;
            }
            let bytes: Vec<u8> = buf[..n as usize].iter().map(|&b| b as u8).collect();
            got.extend_from_slice(&bytes);
        }
        assert_eq!(got, payload);
        let hits_before_back_seek = hits.load(Ordering::Relaxed);

        // Backward seek to offset 5000 serves directly from multi-chunk cache without HTTP requests.
        assert_eq!(unsafe { ytchunk_seek(info.cookie, 5000) }, 5000);
        let mut one = [0i8; 16];
        let n = unsafe { ytchunk_read(info.cookie, one.as_mut_ptr(), one.len() as u64) };
        assert!(n > 0);
        let one_u8: Vec<u8> = one[..n as usize].iter().map(|&b| b as u8).collect();
        assert_eq!(one_u8, payload[5000..5000 + n as usize]);
        assert_eq!(hits.load(Ordering::Relaxed), hits_before_back_seek);
        let tel = reg.telemetry();
        assert!(tel.cache_hits > 0);
        assert_eq!(tel.downloaded_bytes, payload.len() as u64);

        unsafe {
            ytchunk_close(info.cookie);
            drop(Box::from_raw(reg_ptr));
        }
        server.abort();
    }

    #[test]
    fn rejects_oversized_200_bad_content_range_and_truncated_responses() {
        let rt = test_runtime();
        let client = test_client();

        let (url_200, srv_200) = rt.block_on(spawn_mock_http(|_| async {
            let mut res =
                b"HTTP/1.1 200 OK\r\nContent-Length: 999999\r\nConnection: close\r\n\r\n".to_vec();
            res.extend_from_slice(&[b'A'; 4096]);
            res
        }));
        let r_200 = rt.block_on(fetch_range_chunk(
            client.clone(),
            "ua".into(),
            url_200,
            RangeRequestSpec {
                start: 1024,
                end: 2047,
                total_size: 10_000,
                max_chunk_bytes: 2048,
            },
            Arc::new(CancelSignal::new()),
            None,
            None,
        ));
        assert!(r_200.is_err());
        srv_200.abort();

        let (url_bad_cr, srv_bad_cr) = rt.block_on(spawn_mock_http(|_| async {
            let mut res =
                b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-99/10000\r\nContent-Length: 100\r\nConnection: close\r\n\r\n"
                    .to_vec();
            res.extend_from_slice(&[b'B'; 100]);
            res
        }));
        let r_bad_cr = rt.block_on(fetch_range_chunk(
            client.clone(),
            "ua".into(),
            url_bad_cr,
            RangeRequestSpec {
                start: 1024,
                end: 2047,
                total_size: 10_000,
                max_chunk_bytes: 2048,
            },
            Arc::new(CancelSignal::new()),
            None,
            None,
        ));
        assert!(r_bad_cr.is_err());
        srv_bad_cr.abort();

        let (url_trunc, srv_trunc) = rt.block_on(spawn_mock_http(|_| async {
            let mut res =
                b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-1023/10000\r\nConnection: close\r\n\r\n"
                    .to_vec();
            res.extend_from_slice(&[b'C'; 10]);
            res
        }));
        let r_trunc = rt.block_on(fetch_range_chunk(
            client,
            "ua".into(),
            url_trunc,
            RangeRequestSpec {
                start: 0,
                end: 1023,
                total_size: 10_000,
                max_chunk_bytes: 2048,
            },
            Arc::new(CancelSignal::new()),
            None,
            None,
        ));
        assert!(r_trunc.is_err());
        srv_trunc.abort();
    }

    #[test]
    fn handles_416_unsatisfiable_and_429_retry_after_cleanly() {
        let rt = test_runtime();
        let client = test_client();

        let (url_416, srv_416) = rt.block_on(spawn_mock_http(|_| async {
            b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */500\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_vec()
        }));
        let r_416 = rt.block_on(fetch_range_chunk(
            client.clone(),
            "ua".into(),
            url_416,
            RangeRequestSpec {
                start: 1000,
                end: 2023,
                total_size: 10_000,
                max_chunk_bytes: 2048,
            },
            Arc::new(CancelSignal::new()),
            None,
            None,
        ));
        assert_eq!(r_416, Err(FetchError::Fatal(StreamFailure::Io)));
        srv_416.abort();

        let attempt_num = Arc::new(AtomicUsize::new(0));
        let attempt_srv = Arc::clone(&attempt_num);
        let (url_429, srv_429) = rt.block_on(spawn_mock_http(move |_| {
            let attempt_srv = Arc::clone(&attempt_srv);
            async move {
                if attempt_srv.fetch_add(1, Ordering::Relaxed) == 0 {
                    b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec()
                } else {
                    let mut ok = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-255/10000\r\nContent-Length: 256\r\nConnection: close\r\n\r\n".to_vec();
                    ok.extend_from_slice(&[7u8; 256]);
                    ok
                }
            }
        }));
        let metrics = Arc::new(NetMetrics::default());
        let r_429 = rt.block_on(fetch_range_chunk(
            client,
            "ua".into(),
            url_429,
            RangeRequestSpec {
                start: 0,
                end: 255,
                total_size: 10_000,
                max_chunk_bytes: 2048,
            },
            Arc::new(CancelSignal::new()),
            Some(Arc::clone(&metrics)),
            None,
        ));
        assert_eq!(r_429.unwrap().len(), 256);
        assert_eq!(metrics.retry_count.load(Ordering::Relaxed), 1);
        srv_429.abort();
    }

    #[test]
    fn fatal_403_does_not_retry_and_concurrent_cancel_aborts_blocked_read() {
        let rt = test_runtime();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let client = test_client();
        let (url_403, srv_403) = rt.block_on(spawn_mock_http(move |_| {
            let hits_srv = Arc::clone(&hits_srv);
            async move {
                hits_srv.fetch_add(1, Ordering::Relaxed);
                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            }
        }));
        let r_403 = rt.block_on(fetch_range_chunk(
            client,
            "ua".into(),
            url_403,
            RangeRequestSpec {
                start: 0,
                end: 1023,
                total_size: 10_000,
                max_chunk_bytes: 2048,
            },
            Arc::new(CancelSignal::new()),
            None,
            None,
        ));
        assert_eq!(r_403, Err(FetchError::Fatal(StreamFailure::Forbidden)));
        assert_eq!(hits.load(Ordering::Relaxed), 1);
        srv_403.abort();

        let listener = rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let addr = listener.local_addr().unwrap();
        let stall_url = format!("http://{addr}/stall.mp4");
        let stall_srv = rt.spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req = [0u8; 1024];
                let _ = sock.read(&mut req).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-1023/10000\r\nContent-Length: 1024\r\n\r\n")
                    .await;
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        });

        let reg = Arc::new(StreamRegistry::new(
            rt.handle().clone(),
            test_client(),
            "test-ua",
        ));
        let uri = reg.register_media(stall_url, 10_000, true, 1_000_000, Some(1024));
        let c_uri = CString::new(uri).unwrap();
        let reg_ptr = Box::into_raw(Box::new(Arc::clone(&reg)));
        let mut info = MpvStreamCbInfo {
            cookie: std::ptr::null_mut(),
            read_fn: None,
            seek_fn: None,
            size_fn: None,
            close_fn: None,
            cancel_fn: None,
        };
        assert_eq!(
            unsafe { ytchunk_open(reg_ptr.cast(), c_uri.as_ptr().cast_mut(), &raw mut info) },
            0
        );
        let cookie_addr = info.cookie as usize;
        let cancel_thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            unsafe { ytchunk_cancel(cookie_addr as *mut c_void) };
        });

        let t0 = std::time::Instant::now();
        let mut buf = [0i8; 64];
        let n = unsafe { ytchunk_read(info.cookie, buf.as_mut_ptr(), 64) };
        let elapsed = t0.elapsed();
        cancel_thread.join().unwrap();
        assert_eq!(n, -1);
        assert!(elapsed < Duration::from_secs(2));

        reg.bump_epoch();
        let mut info2 = MpvStreamCbInfo {
            cookie: std::ptr::null_mut(),
            read_fn: None,
            seek_fn: None,
            size_fn: None,
            close_fn: None,
            cancel_fn: None,
        };
        assert_eq!(
            unsafe { ytchunk_open(reg_ptr.cast(), c_uri.as_ptr().cast_mut(), &raw mut info2) },
            MPV_ERROR_LOADING_FAILED
        );

        unsafe {
            ytchunk_close(info.cookie);
            drop(Box::from_raw(reg_ptr));
        }
        stall_srv.abort();
    }

    #[test]
    fn alternate_cdn_host_rewrites_mn_and_fvip_cleanly() {
        let orig = "https://rr3---sn-a5mlrnls.googlevideo.com/videoplayback?itag=401&mn=sn-a5mlrnls,sn-a5mekn6k&fvip=5&ip=1.2.3.4";
        let alt = alternate_cdn_host(orig).unwrap();
        assert!(alt.starts_with("https://rr5---sn-a5mekn6k.googlevideo.com/videoplayback?"));
        let second = alternate_cdn_host(&alt).unwrap();
        assert!(second.starts_with("https://rr5---sn-a5mlrnls.googlevideo.com/videoplayback?"));
        assert_eq!(alternate_cdn_host("https://example.com/video?mn=a,b"), None);
    }

    #[test]
    fn records_forbidden_failure_for_active_epoch_only() {
        let rt = test_runtime();
        let reg = StreamRegistry::new(rt.handle().clone(), test_client(), "ua");
        let ep1 = reg.current_epoch();
        reg.record_failure(ep1, StreamFailure::Forbidden);
        assert_eq!(reg.take_failure(ep1), Some(StreamFailure::Forbidden));
        assert_eq!(reg.take_failure(ep1), None);

        reg.record_failure(ep1, StreamFailure::Io);
        let ep2 = reg.bump_epoch();
        assert_eq!(reg.take_failure(ep1), None);
        reg.record_failure(ep1, StreamFailure::Forbidden);
        assert_eq!(reg.take_failure(ep2), None);
    }

    #[test]
    fn coalesces_concurrent_readers_and_cancels_stalled_prefetch_on_seek() {
        let rt = test_runtime();
        let chunk0_hits = Arc::new(AtomicUsize::new(0));
        let stalled_hits = Arc::new(AtomicUsize::new(0));
        let chunk0_hits_srv = Arc::clone(&chunk0_hits);
        let stalled_hits_srv = Arc::clone(&stalled_hits);
        let payload: Vec<u8> = (0u8..=255).cycle().take(1_048_576).collect();
        let body = Arc::new(payload.clone());

        let (url, server) = rt.block_on(spawn_mock_http(move |req| {
            let body = Arc::clone(&body);
            let chunk0_hits_srv = Arc::clone(&chunk0_hits_srv);
            let stalled_hits_srv = Arc::clone(&stalled_hits_srv);
            async move {
                let range_line = req
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                    .unwrap();
                let (s, e) = range_line
                    .split("bytes=")
                    .nth(1)
                    .unwrap()
                    .trim()
                    .split_once('-')
                    .unwrap();
                let start: usize = s.parse().unwrap();
                let end: usize = e.parse::<usize>().unwrap().min(body.len() - 1);
                if start == 0 {
                    chunk0_hits_srv.fetch_add(1, Ordering::Relaxed);
                    tokio::time::sleep(Duration::from_millis(80)).await;
                } else if (65_536..700_000).contains(&start) {
                    stalled_hits_srv.fetch_add(1, Ordering::Relaxed);
                    tokio::time::sleep(Duration::from_secs(15)).await;
                }
                let slice = &body[start..=end];
                let mut hdr = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len(),
                    slice.len()
                )
                .into_bytes();
                hdr.extend_from_slice(slice);
                hdr
            }
        }));

        let reg = Arc::new(StreamRegistry::new(
            rt.handle().clone(),
            test_client(),
            "test-ua",
        ));
        let uri = reg.register_media(url, payload.len() as u64, true, 1_000_000, Some(65_536));
        let c_uri = CString::new(uri).unwrap();
        let reg_ptr = Box::into_raw(Box::new(Arc::clone(&reg)));

        let mut info_a = MpvStreamCbInfo {
            cookie: std::ptr::null_mut(),
            read_fn: None,
            seek_fn: None,
            size_fn: None,
            close_fn: None,
            cancel_fn: None,
        };
        let mut info_b = MpvStreamCbInfo {
            cookie: std::ptr::null_mut(),
            read_fn: None,
            seek_fn: None,
            size_fn: None,
            close_fn: None,
            cancel_fn: None,
        };
        assert_eq!(
            unsafe { ytchunk_open(reg_ptr.cast(), c_uri.as_ptr().cast_mut(), &raw mut info_a) },
            0
        );
        assert_eq!(
            unsafe { ytchunk_open(reg_ptr.cast(), c_uri.as_ptr().cast_mut(), &raw mut info_b) },
            0
        );

        let a_addr = info_a.cookie as usize;
        let b_addr = info_b.cookie as usize;
        let t_a = std::thread::spawn(move || {
            let mut buf = [0i8; 64];
            let n = unsafe { ytchunk_read(a_addr as *mut c_void, buf.as_mut_ptr(), 64) };
            (n, buf.iter().map(|&b| b as u8).collect::<Vec<u8>>())
        });
        let t_b = std::thread::spawn(move || {
            let ck = b_addr as *mut c_void;
            assert_eq!(unsafe { ytchunk_seek(ck, 1024) }, 1024);
            let mut buf = [0i8; 64];
            let n = unsafe { ytchunk_read(ck, buf.as_mut_ptr(), 64) };
            (n, buf.iter().map(|&b| b as u8).collect::<Vec<u8>>())
        });

        let (na, ba) = t_a.join().unwrap();
        let (nb, bb) = t_b.join().unwrap();
        assert_eq!(na, 64);
        assert_eq!(nb, 64);
        assert_eq!(ba, payload[0..64]);
        assert_eq!(bb, payload[1024..1088]);
        assert_eq!(
            chunk0_hits.load(Ordering::Relaxed),
            1,
            "overlapping concurrent reads must coalesce onto one HTTP range fetch"
        );

        // Wait briefly so background lookahead prefetches start into the stalled range.
        std::thread::sleep(Duration::from_millis(60));
        let t_seek = std::time::Instant::now();
        assert_eq!(unsafe { ytchunk_seek(info_a.cookie, 800_000) }, 800_000);
        let mut seek_buf = [0i8; 64];
        let ns = unsafe { ytchunk_read(info_a.cookie, seek_buf.as_mut_ptr(), 64) };
        let seek_elapsed = t_seek.elapsed();
        assert_eq!(ns, 64);
        assert!(
            seek_elapsed < Duration::from_secs(1),
            "far seek must bypass stalled prefetch workers immediately, took {seek_elapsed:?}"
        );
        let seek_u8: Vec<u8> = seek_buf.iter().map(|&b| b as u8).collect();
        assert_eq!(seek_u8, payload[800_000..800_064]);

        let tel = reg.telemetry();
        assert!(tel.downloaded_bytes > tel.consumed_bytes);
        assert!(stalled_hits.load(Ordering::Relaxed) >= 1);

        unsafe {
            ytchunk_close(info_a.cookie);
            ytchunk_close(info_b.cookie);
            drop(Box::from_raw(reg_ptr));
        }
        server.abort();
    }

    #[test]
    fn recovers_from_slow_drip_throttled_socket_via_connection_close_retry() {
        let rt = test_runtime();
        let client = test_client();
        let payload: Vec<u8> = (0u8..=255).cycle().take(204_800).collect();
        let body = Arc::new(payload.clone());
        let saw_retry_close = Arc::new(AtomicBool::new(false));
        let hits = Arc::new(AtomicUsize::new(0));
        let saw_srv = Arc::clone(&saw_retry_close);
        let hits_srv = Arc::clone(&hits);

        let listener = rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}/drip.mp4");
        let srv = rt.spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let body = Arc::clone(&body);
                let hits_srv = Arc::clone(&hits_srv);
                let saw_srv = Arc::clone(&saw_srv);
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 4096];
                    let n = sock.read(&mut req_buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&req_buf[..n]).to_ascii_lowercase();
                    let attempt_hit = hits_srv.fetch_add(1, Ordering::Relaxed);
                    let hdr = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{}/{}\r\nContent-Length: {}\r\n\r\n",
                        body.len() - 1,
                        body.len(),
                        body.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    if attempt_hit == 0 {
                        // Dribble ~5 KB/s so packet timeout never fires, forcing slow-drip abort.
                        for chunk in body.chunks(1024).take(40) {
                            if sock.write_all(chunk).await.is_err() {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(180)).await;
                        }
                    } else {
                        if req.contains("connection: close") {
                            saw_srv.store(true, Ordering::Release);
                        }
                        let _ = sock.write_all(&body).await;
                    }
                });
            }
        });

        let metrics = Arc::new(NetMetrics::default());
        let t0 = std::time::Instant::now();
        let res = rt.block_on(fetch_range_chunk(
            client,
            "ua".into(),
            url,
            RangeRequestSpec {
                start: 0,
                end: (payload.len() - 1) as u64,
                total_size: payload.len() as u64,
                max_chunk_bytes: 512 * 1024,
            },
            Arc::new(CancelSignal::new()),
            Some(Arc::clone(&metrics)),
            None,
        ));
        let elapsed = t0.elapsed();
        srv.abort();

        assert_eq!(res.unwrap(), payload);
        assert!(
            elapsed < Duration::from_secs(5),
            "slow-drip retry took too long: {elapsed:?}"
        );
        assert!(saw_retry_close.load(Ordering::Acquire));
        assert!(metrics.retry_count.load(Ordering::Relaxed) >= 1);
    }

    #[test]
    fn forbidden_latches_stream_and_stops_demuxer_retry_storm() {
        let rt = test_runtime();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let (url, srv) = rt.block_on(spawn_mock_http(move |_| {
            let hits_srv = Arc::clone(&hits_srv);
            async move {
                hits_srv.fetch_add(1, Ordering::Relaxed);
                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            }
        }));

        let reg = Arc::new(StreamRegistry::new(
            rt.handle().clone(),
            test_client(),
            "ua",
        ));
        let uri = reg.register_media(url, 100_000, true, 1_000_000, Some(4096));
        let epoch = reg.current_epoch();
        let c_uri = CString::new(uri).unwrap();
        let reg_ptr = Box::into_raw(Box::new(Arc::clone(&reg)));
        let mut info = MpvStreamCbInfo {
            cookie: std::ptr::null_mut(),
            read_fn: None,
            seek_fn: None,
            size_fn: None,
            close_fn: None,
            cancel_fn: None,
        };
        assert_eq!(
            unsafe { ytchunk_open(reg_ptr.cast(), c_uri.as_ptr().cast_mut(), &raw mut info) },
            0
        );

        let mut buf = [0i8; 64];
        assert_eq!(
            unsafe { ytchunk_read(info.cookie, buf.as_mut_ptr(), 64) },
            -1
        );
        assert_eq!(reg.take_failure(epoch), Some(StreamFailure::Forbidden));
        for off in [5000i64, 10_000, 20_000, 50_000] {
            assert_eq!(unsafe { ytchunk_seek(info.cookie, off) }, off);
            assert_eq!(
                unsafe { ytchunk_read(info.cookie, buf.as_mut_ptr(), 64) },
                -1
            );
        }
        assert_eq!(
            hits.load(Ordering::Relaxed),
            1,
            "latched 403 must stop follow-up demuxer seeks from issuing repeated HTTP 403 hits"
        );

        unsafe {
            ytchunk_close(info.cookie);
            drop(Box::from_raw(reg_ptr));
        }
        srv.abort();
    }

    #[test]
    fn transfer_guard_releases_active_downloads_on_abort_and_reset() {
        let rt = test_runtime();
        let listener = rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}/stall.mp4");
        let srv = rt.spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut req = [0u8; 1024];
                    let _ = sock.read(&mut req).await;
                    let _ = sock
                        .write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-1023/10000\r\nContent-Length: 1024\r\n\r\n")
                        .await;
                    tokio::time::sleep(Duration::from_secs(10)).await;
                });
            }
        });

        let metrics = Arc::new(NetMetrics::default());
        let metrics_bg = Arc::clone(&metrics);
        let client = test_client();
        let sig = Arc::new(CancelSignal::new());
        let jh = rt.spawn(async move {
            fetch_range_once(
                &client,
                "ua",
                &url,
                RangeRequestSpec {
                    start: 0,
                    end: 1023,
                    total_size: 10_000,
                    max_chunk_bytes: 2048,
                },
                &sig,
                Some(&metrics_bg),
                None,
                false,
            )
            .await
        });
        // Wait for begin_transfer to increment active_downloads before aborting the task.
        for _ in 0..50 {
            if metrics.active_downloads.load(Ordering::Acquire) > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(metrics.active_downloads.load(Ordering::Acquire), 1);
        jh.abort();
        let _ = rt.block_on(jh);
        assert_eq!(
            metrics.active_downloads.load(Ordering::Acquire),
            0,
            "aborted fetch_range_once must still release active_downloads via Drop"
        );

        // Resetting session mid-transfer followed by late TransferGuard drop must never underflow.
        metrics.begin_transfer();
        metrics.reset_stream_session();
        metrics.end_transfer();
        assert_eq!(metrics.active_downloads.load(Ordering::Acquire), 0);
        srv.abort();
    }

    #[test]
    fn retries_429_without_retry_after_and_502_server_errors() {
        let rt = test_runtime();
        let client = test_client();
        let hit = Arc::new(AtomicUsize::new(0));
        let hit_srv = Arc::clone(&hit);
        let (url, srv) = rt.block_on(spawn_mock_http(move |_| {
            let hit_srv = Arc::clone(&hit_srv);
            async move {
                match hit_srv.fetch_add(1, Ordering::Relaxed) {
                    0 => b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec(),
                    1 => b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_vec(),
                    _ => {
                        let mut ok = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-127/1000\r\nContent-Length: 128\r\nConnection: close\r\n\r\n".to_vec();
                        ok.extend_from_slice(&[9u8; 128]);
                        ok
                    }
                }
            }
        }));
        let t0 = std::time::Instant::now();
        let metrics = Arc::new(NetMetrics::default());
        let res = rt.block_on(fetch_range_chunk(
            client,
            "ua".into(),
            url,
            RangeRequestSpec {
                start: 0,
                end: 127,
                total_size: 1000,
                max_chunk_bytes: 2048,
            },
            Arc::new(CancelSignal::new()),
            Some(Arc::clone(&metrics)),
            None,
        ));
        assert_eq!(res.unwrap(), vec![9u8; 128]);
        assert!(
            t0.elapsed() >= Duration::from_millis(900),
            "429 without Retry-After should wait >=1s instead of tight-looping"
        );
        assert_eq!(metrics.retry_count.load(Ordering::Relaxed), 2);
        srv.abort();
    }

    #[test]
    fn paused_stream_freezes_prefetch_and_small_seek_updates_cursor() {
        let rt = test_runtime();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let payload: Vec<u8> = (0u8..=255).cycle().take(512 * 1024).collect();
        let body = Arc::new(payload.clone());
        let (url, srv) = rt.block_on(spawn_mock_http(move |req| {
            let hits_srv = Arc::clone(&hits_srv);
            let body = Arc::clone(&body);
            async move {
                hits_srv.fetch_add(1, Ordering::Relaxed);
                let range_line = req
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                    .unwrap();
                let (s, e) = range_line
                    .split("bytes=")
                    .nth(1)
                    .unwrap()
                    .trim()
                    .split_once('-')
                    .unwrap();
                let start: usize = s.parse().unwrap();
                let end: usize = e.parse::<usize>().unwrap().min(body.len() - 1);
                let slice = &body[start..=end];
                let mut hdr = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len(),
                    slice.len()
                )
                .into_bytes();
                hdr.extend_from_slice(slice);
                hdr
            }
        }));

        let reg = Arc::new(StreamRegistry::new(
            rt.handle().clone(),
            test_client(),
            "ua",
        ));
        reg.set_paused(true);
        let uri = reg.register_media(url, payload.len() as u64, true, 1_000_000, Some(65_536));
        let c_uri = CString::new(uri).unwrap();
        let reg_ptr = Box::into_raw(Box::new(Arc::clone(&reg)));
        let mut info = MpvStreamCbInfo {
            cookie: std::ptr::null_mut(),
            read_fn: None,
            seek_fn: None,
            size_fn: None,
            close_fn: None,
            cancel_fn: None,
        };
        assert_eq!(
            unsafe { ytchunk_open(reg_ptr.cast(), c_uri.as_ptr().cast_mut(), &raw mut info) },
            0
        );

        let mut buf = [0i8; 64];
        assert_eq!(
            unsafe { ytchunk_read(info.cookie, buf.as_mut_ptr(), 64) },
            64
        );
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(
            hits.load(Ordering::Relaxed),
            1,
            "paused stream must fetch only the demanded chunk and skip background prefetch"
        );

        // Non-far seek inside [old-256K, old+2M] still reads accurately and updates cursor.
        assert_eq!(unsafe { ytchunk_seek(info.cookie, 16_384) }, 16_384);
        assert_eq!(
            unsafe { ytchunk_read(info.cookie, buf.as_mut_ptr(), 64) },
            64
        );
        let got: Vec<u8> = buf.iter().map(|&b| b as u8).collect();
        assert_eq!(got, payload[16_384..16_448]);

        unsafe {
            ytchunk_close(info.cookie);
            drop(Box::from_raw(reg_ptr));
        }
        srv.abort();
    }

    #[test]
    fn alternate_cdn_host_rejects_spoofed_mn_or_userinfo_urls() {
        let ok = alternate_cdn_host(
            "https://rr1---sn-a5mlrn7z.googlevideo.com/videoplayback?mn=sn-a5mlrn7z%2Csn-p5qs7ner&fvip=3",
        )
        .unwrap();
        assert!(ok.starts_with("https://rr3---sn-p5qs7ner.googlevideo.com/"));

        assert_eq!(
            alternate_cdn_host(
                "https://rr1---sn-a.googlevideo.com/videoplayback?mn=evil.com%2Cbad.host&fvip=2"
            ),
            None
        );
        assert_eq!(
            alternate_cdn_host(
                "https://evil@rr1---sn-a.googlevideo.com/videoplayback?mn=sn-a,sn-b&fvip=2"
            ),
            None
        );
    }
}
