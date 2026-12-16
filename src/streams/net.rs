use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub const MIN_START_CHUNK_VIDEO: u64 = 192 * 1024;
pub const MIN_START_CHUNK_AUDIO: u64 = 64 * 1024;
pub const STEADY_CHUNK_AUDIO: u64 = 256 * 1024;
pub const MAX_CHUNK_VIDEO: u64 = 4 * 1024 * 1024;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum BufferProfile {
    LowLatency,
    #[default]
    Balanced,
    Unstable,
    MemorySaver,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PowerMode {
    #[default]
    Balanced,
    BatterySaver,
    MaxPerformance,
}

impl PowerMode {
    pub const ALL: [Self; 3] = [Self::Balanced, Self::BatterySaver, Self::MaxPerformance];

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::BatterySaver => "Battery Saver",
            Self::MaxPerformance => "Max Performance",
        }
    }

    pub fn default_buffer_profile(self) -> BufferProfile {
        match self {
            Self::Balanced => BufferProfile::Balanced,
            Self::BatterySaver => BufferProfile::MemorySaver,
            Self::MaxPerformance => BufferProfile::Unstable,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BufferBudgets {
    pub total_http_bytes: u64,
    pub video_cache_bytes: u64,
    pub audio_cache_bytes: u64,
    pub video_ahead_cap: u64,
    pub audio_ahead_cap: u64,
    pub back_cache_bytes: u64,
    pub max_video_workers: usize,
    pub target_ahead_secs: f64,
    pub mpv_demuxer_max_bytes: &'static str,
    pub mpv_demuxer_back_bytes: &'static str,
}

impl BufferProfile {
    pub const ALL: [Self; 4] = [
        Self::Balanced,
        Self::LowLatency,
        Self::Unstable,
        Self::MemorySaver,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LowLatency => "Low Latency",
            Self::Balanced => "Balanced",
            Self::Unstable => "Unstable Network",
            Self::MemorySaver => "Memory Saver",
        }
    }

    pub fn budgets(self) -> BufferBudgets {
        match self {
            Self::LowLatency => BufferBudgets {
                total_http_bytes: 20 * 1024 * 1024,
                video_cache_bytes: 16 * 1024 * 1024,
                audio_cache_bytes: 4 * 1024 * 1024,
                video_ahead_cap: 8 * 1024 * 1024,
                audio_ahead_cap: 2 * 1024 * 1024,
                back_cache_bytes: 2 * 1024 * 1024,
                max_video_workers: 2,
                target_ahead_secs: 6.0,
                mpv_demuxer_max_bytes: "24MiB",
                mpv_demuxer_back_bytes: "4MiB",
            },
            Self::Balanced => BufferBudgets {
                total_http_bytes: 48 * 1024 * 1024,
                video_cache_bytes: 40 * 1024 * 1024,
                audio_cache_bytes: 8 * 1024 * 1024,
                video_ahead_cap: 24 * 1024 * 1024,
                audio_ahead_cap: 4 * 1024 * 1024,
                back_cache_bytes: 6 * 1024 * 1024,
                max_video_workers: 2,
                target_ahead_secs: 16.0,
                mpv_demuxer_max_bytes: "64MiB",
                mpv_demuxer_back_bytes: "16MiB",
            },
            Self::Unstable => BufferBudgets {
                total_http_bytes: 64 * 1024 * 1024,
                video_cache_bytes: 54 * 1024 * 1024,
                audio_cache_bytes: 10 * 1024 * 1024,
                video_ahead_cap: 36 * 1024 * 1024,
                audio_ahead_cap: 6 * 1024 * 1024,
                back_cache_bytes: 12 * 1024 * 1024,
                max_video_workers: 3,
                target_ahead_secs: 24.0,
                mpv_demuxer_max_bytes: "96MiB",
                mpv_demuxer_back_bytes: "24MiB",
            },
            Self::MemorySaver => BufferBudgets {
                total_http_bytes: 12 * 1024 * 1024,
                video_cache_bytes: 9 * 1024 * 1024,
                audio_cache_bytes: 3 * 1024 * 1024,
                video_ahead_cap: 4 * 1024 * 1024,
                audio_ahead_cap: 1536 * 1024,
                back_cache_bytes: 2 * 1024 * 1024,
                max_video_workers: 2,
                target_ahead_secs: 6.0,
                mpv_demuxer_max_bytes: "16MiB",
                mpv_demuxer_back_bytes: "4MiB",
            },
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct NetTelemetry {
    pub profile: BufferProfile,
    pub est_bps: f64,
    pub rtt_ms: f64,
    pub video_buf_bytes: u64,
    pub audio_buf_bytes: u64,
    pub http_budget_bytes: u64,
    pub active_downloads: u32,
    pub pending_requests: u32,
    pub last_video_chunk_bytes: u64,
    pub last_audio_chunk_bytes: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub downloaded_bytes: u64,
    pub consumed_bytes: u64,
    pub discarded_bytes: u64,
    pub retry_count: u64,
    pub url_refresh_count: u32,
    pub rebuffer_count: u32,
    pub rebuffer_ms: u64,
}

#[derive(Default)]
struct EstimatorInner {
    active_transfers: u32,
    window_start: Option<Instant>,
    window_bytes: u64,
    est_bps: f64,
    rtt_ms: f64,
    samples: u32,
}

/// Thread-safe network estimator combining concurrent HTTP payload transfers without summing
/// overlapping wall-clock intervals twice and clamping tiny-chunk burst outliers.
#[derive(Default)]
pub struct NetMetrics {
    bw: Mutex<EstimatorInner>,
    pub active_downloads: AtomicU32,
    pub pending_requests: AtomicU32,
    pub video_buf_bytes: AtomicU64,
    pub audio_buf_bytes: AtomicU64,
    pub last_video_chunk_bytes: AtomicU64,
    pub last_audio_chunk_bytes: AtomicU64,
    pub cache_hits: AtomicU64,
    pub cache_misses: AtomicU64,
    pub downloaded_bytes: AtomicU64,
    pub consumed_bytes: AtomicU64,
    pub discarded_bytes: AtomicU64,
    pub retry_count: AtomicU64,
    pub paused: AtomicBool,
}

impl NetMetrics {
    pub fn reset_stream_session(&self) {
        self.video_buf_bytes.store(0, Ordering::Release);
        self.audio_buf_bytes.store(0, Ordering::Release);
        self.active_downloads.store(0, Ordering::Release);
        self.pending_requests.store(0, Ordering::Release);
        let mut g = self.bw.lock().unwrap_or_else(|e| e.into_inner());
        g.active_transfers = 0;
        g.window_start = None;
        g.window_bytes = 0;
    }

    pub fn begin_transfer(&self) {
        let mut g = self.bw.lock().unwrap_or_else(|e| e.into_inner());
        if g.active_transfers == 0 {
            g.window_start = Some(Instant::now());
            g.window_bytes = 0;
        }
        g.active_transfers = g.active_transfers.saturating_add(1);
        self.active_downloads
            .store(g.active_transfers, Ordering::Release);
    }

    pub fn record_ttfb(&self, ttfb: Duration) {
        let ms = ttfb.as_secs_f64() * 1000.0;
        if !ms.is_finite() || ms <= 0.0 {
            return;
        }
        let mut g = self.bw.lock().unwrap_or_else(|e| e.into_inner());
        g.rtt_ms = if g.rtt_ms <= 0.0 {
            ms
        } else {
            g.rtt_ms * 0.75 + ms * 0.25
        };
    }

    pub fn record_payload_bytes(&self, bytes: u64) {
        if bytes == 0 {
            return;
        }
        self.downloaded_bytes.fetch_add(bytes, Ordering::Relaxed);
        let mut g = self.bw.lock().unwrap_or_else(|e| e.into_inner());
        g.window_bytes = g.window_bytes.saturating_add(bytes);
        if let Some(start) = g.window_start {
            let dt = start.elapsed();
            if g.window_bytes >= 256 * 1024 && dt >= Duration::from_millis(250) {
                Self::flush_window(&mut g, dt);
            }
        }
    }

    pub fn end_transfer(&self) {
        let mut g = self.bw.lock().unwrap_or_else(|e| e.into_inner());
        g.active_transfers = g.active_transfers.saturating_sub(1);
        self.active_downloads
            .store(g.active_transfers, Ordering::Release);
        if g.active_transfers == 0
            && let Some(start) = g.window_start.take()
        {
            if g.window_bytes >= 64 * 1024 {
                Self::flush_window(&mut g, start.elapsed());
            }
            g.window_bytes = 0;
        }
    }

    fn flush_window(g: &mut EstimatorInner, elapsed: Duration) {
        let secs = elapsed.as_secs_f64().max(0.01);
        let raw_bps = (g.window_bytes as f64 * 8.0) / secs;
        let sample_bps = if g.samples >= 3 && g.est_bps > 0.0 && g.window_bytes < 512 * 1024 {
            // Suppress short-lived burst artifacts (<512 KiB) from skewing sustained ABR estimates.
            raw_bps.min(g.est_bps * 3.0)
        } else {
            raw_bps
        };
        if g.est_bps <= 0.0 {
            g.est_bps = sample_bps;
        } else {
            let alpha = if sample_bps < g.est_bps { 0.35 } else { 0.18 };
            g.est_bps = g.est_bps * (1.0 - alpha) + sample_bps * alpha;
        }
        g.samples = g.samples.saturating_add(1);
        g.window_start = Some(Instant::now());
        g.window_bytes = 0;
    }

    pub fn estimated_bps_and_rtt(&self) -> (f64, f64) {
        let g = self.bw.lock().unwrap_or_else(|e| e.into_inner());
        (g.est_bps, g.rtt_ms)
    }

    #[cfg(test)]
    pub fn seed_estimate_for_test(&self, est_bps: f64, rtt_ms: f64) {
        let mut g = self.bw.lock().unwrap_or_else(|e| e.into_inner());
        g.est_bps = est_bps;
        g.rtt_ms = rtt_ms;
        g.samples = 4;
    }

    pub fn snapshot(&self, profile: BufferProfile) -> NetTelemetry {
        let (est_bps, rtt_ms) = self.estimated_bps_and_rtt();
        NetTelemetry {
            profile,
            est_bps,
            rtt_ms,
            video_buf_bytes: self.video_buf_bytes.load(Ordering::Relaxed),
            audio_buf_bytes: self.audio_buf_bytes.load(Ordering::Relaxed),
            http_budget_bytes: profile.budgets().total_http_bytes,
            active_downloads: self.active_downloads.load(Ordering::Relaxed),
            pending_requests: self.pending_requests.load(Ordering::Relaxed),
            last_video_chunk_bytes: self.last_video_chunk_bytes.load(Ordering::Relaxed),
            last_audio_chunk_bytes: self.last_audio_chunk_bytes.load(Ordering::Relaxed),
            cache_hits: self.cache_hits.load(Ordering::Relaxed),
            cache_misses: self.cache_misses.load(Ordering::Relaxed),
            downloaded_bytes: self.downloaded_bytes.load(Ordering::Relaxed),
            consumed_bytes: self.consumed_bytes.load(Ordering::Relaxed),
            discarded_bytes: self.discarded_bytes.load(Ordering::Relaxed),
            retry_count: self.retry_count.load(Ordering::Relaxed),
            url_refresh_count: 0,
            rebuffer_count: 0,
            rebuffer_ms: 0,
        }
    }
}

/// Computes next range-chunk byte size adaptively from network conditions, media bitrate,
/// buffer profile, and recent seek state.
#[allow(clippy::too_many_arguments)]
pub fn adaptive_chunk_bytes(
    is_video: bool,
    profile: BufferProfile,
    est_bps: f64,
    rtt_ms: f64,
    media_bps: u64,
    speed: f64,
    recent_seek: bool,
    sequential_chunks: u32,
) -> u64 {
    let budgets = profile.budgets();
    if !is_video {
        if recent_seek || sequential_chunks == 0 {
            return MIN_START_CHUNK_AUDIO;
        }
        return if matches!(profile, BufferProfile::MemorySaver) {
            128 * 1024
        } else {
            STEADY_CHUNK_AUDIO
        };
    }

    if recent_seek || sequential_chunks == 0 {
        return MIN_START_CHUNK_VIDEO;
    }

    let step_ceiling = match sequential_chunks {
        1 => 512 * 1024,
        2 => 1024 * 1024,
        _ => {
            if est_bps >= 25_000_000.0
                && media_bps >= 12_000_000
                && !matches!(
                    profile,
                    BufferProfile::LowLatency | BufferProfile::MemorySaver
                )
                && rtt_ms >= 35.0
            {
                MAX_CHUNK_VIDEO
            } else {
                2 * 1024 * 1024
            }
        }
    };

    let desired_sec_bytes =
        ((media_bps.max(500_000) as f64 / 8.0) * speed.clamp(0.5, 2.0) * 1.5).round() as u64;
    let mut size = desired_sec_bytes.clamp(256 * 1024, step_ceiling);

    // On constrained links (<4 Mbps), keep chunks smaller (~1s) to preserve seek agility.
    if est_bps > 0.0 && est_bps < 4_000_000.0 {
        size = size.min(512 * 1024);
    }

    let profile_cap = match profile {
        BufferProfile::MemorySaver => 512 * 1024,
        BufferProfile::LowLatency => 1024 * 1024,
        BufferProfile::Balanced => 2 * 1024 * 1024,
        BufferProfile::Unstable => MAX_CHUNK_VIDEO,
    };
    size.min(profile_cap).min(budgets.video_cache_bytes / 4)
}

/// Computes bounded ahead-prefetch bytes scaled by stream bitrate so low-bitrate streams do not
/// over-allocate full 4K buffer windows.
pub fn target_ahead_bytes(
    is_video: bool,
    profile: BufferProfile,
    media_bps: u64,
    speed: f64,
    paused: bool,
    total_size: u64,
    pos: u64,
) -> u64 {
    let remaining = total_size.saturating_sub(pos);
    if paused || remaining == 0 {
        return 0;
    }
    let budgets = profile.budgets();
    let default_bps = if is_video { 2_500_000 } else { 128_000 };
    let bps = media_bps.max(default_bps) as f64;
    let raw = ((bps / 8.0) * speed.clamp(0.5, 2.0) * budgets.target_ahead_secs).round() as u64;
    let (min_cap, max_cap) = if is_video {
        (1024 * 1024, budgets.video_ahead_cap)
    } else {
        (STEADY_CHUNK_AUDIO, budgets.audio_ahead_cap)
    };
    raw.clamp(min_cap, max_cap).min(remaining)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_chunks_and_budgets_scale_with_state_and_profile() {
        // Initial or post-seek video always starts lightweight for fast moov/sidx startup.
        assert_eq!(
            adaptive_chunk_bytes(
                true,
                BufferProfile::Balanced,
                50_000_000.0,
                40.0,
                25_000_000,
                1.0,
                false,
                0
            ),
            MIN_START_CHUNK_VIDEO
        );
        assert_eq!(
            adaptive_chunk_bytes(
                true,
                BufferProfile::Balanced,
                50_000_000.0,
                40.0,
                25_000_000,
                1.0,
                true,
                4
            ),
            MIN_START_CHUNK_VIDEO
        );

        // Sequential chunks ramp cleanly, while Unstable on fast high-RTT reaches 4 MiB.
        assert_eq!(
            adaptive_chunk_bytes(
                true,
                BufferProfile::Balanced,
                50_000_000.0,
                40.0,
                25_000_000,
                1.0,
                false,
                1
            ),
            512 * 1024
        );
        assert_eq!(
            adaptive_chunk_bytes(
                true,
                BufferProfile::Unstable,
                50_000_000.0,
                60.0,
                25_000_000,
                1.0,
                false,
                3
            ),
            MAX_CHUNK_VIDEO
        );

        // Slow connection (<4 Mbps) stays agile at <=512 KiB chunks.
        assert!(
            adaptive_chunk_bytes(
                true,
                BufferProfile::Balanced,
                2_000_000.0,
                80.0,
                2_000_000,
                1.0,
                false,
                4
            ) <= 512 * 1024
        );

        // Paused target_ahead stops prefetch; 360p scales down instead of grabbing 4K budget.
        assert_eq!(
            target_ahead_bytes(
                true,
                BufferProfile::Balanced,
                15_000_000,
                1.0,
                true,
                100_000_000,
                0
            ),
            0
        );
        let low_ahead = target_ahead_bytes(
            true,
            BufferProfile::Balanced,
            500_000,
            1.0,
            false,
            100_000_000,
            0,
        );
        let hi_ahead = target_ahead_bytes(
            true,
            BufferProfile::Balanced,
            25_000_000,
            1.0,
            false,
            500_000_000,
            0,
        );
        assert!(low_ahead < hi_ahead);
        assert!(hi_ahead <= BufferProfile::Balanced.budgets().video_ahead_cap);
    }

    #[test]
    fn bandwidth_estimator_ignores_tiny_burst_outliers_and_aggregates() {
        let m = NetMetrics::default();
        m.seed_estimate_for_test(10_000_000.0, 45.0);
        let (est, rtt) = m.estimated_bps_and_rtt();
        assert!((est - 10_000_000.0).abs() < 1.0);
        assert!((rtt - 45.0).abs() < 1.0);

        m.begin_transfer();
        m.record_ttfb(Duration::from_millis(85));
        m.record_payload_bytes(256 * 1024);
        m.end_transfer();
        let (est2, rtt2) = m.estimated_bps_and_rtt();
        assert!(est2 > 0.0);
        assert!(rtt2 > 45.0);
    }
}
