use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::api::InnerTubeSession;
use crate::auth::Session;
use crate::mpv::PlaybackStatus;
use crate::streams::net::{BufferProfile, NetTelemetry, PowerMode};
use crate::streams::quality::QualityMode;
use crate::streams::resolver::{pick_audio, pick_video, probe_bytes, resolve_query};

pub fn trace_enabled() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var_os("YT_TRACE").is_some())
}

pub fn shot_path() -> Option<&'static OsStr> {
    static V: OnceLock<Option<OsString>> = OnceLock::new();
    V.get_or_init(|| std::env::var_os("YT_SHOT")).as_deref()
}

pub fn no_vsync() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var_os("YT_NO_VSYNC").is_some())
}

pub fn auto_captions_env() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var_os("YT_CAPTIONS").is_some())
}

pub fn no_chunk_env() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var_os("YT_NO_CHUNK").is_some())
}

#[derive(Default)]
pub struct FrameStats {
    ui_ms: Vec<f32>,
    cpu_gl_ms: Vec<f32>,
    gpu_gl_ms: Vec<f32>,
}

impl FrameStats {
    pub fn record(&mut self, ui_ms: f32, cpu_gl_ms: Option<f32>, gpu_gl_ms: Option<f32>) {
        if !trace_enabled() {
            return;
        }
        const MAX_SAMPLES: usize = 8192;
        if self.ui_ms.len() < MAX_SAMPLES && ui_ms.is_finite() {
            self.ui_ms.push(ui_ms);
        }
        if let Some(c) = cpu_gl_ms
            && self.cpu_gl_ms.len() < MAX_SAMPLES
            && c.is_finite()
        {
            self.cpu_gl_ms.push(c);
        }
        if let Some(g) = gpu_gl_ms
            && self.gpu_gl_ms.len() < MAX_SAMPLES
            && g.is_finite()
        {
            self.gpu_gl_ms.push(g);
        }
    }

    pub fn print_summary(&self) {
        if !trace_enabled() || self.ui_ms.is_empty() {
            return;
        }
        let pct = |src: &[f32], p: f32| -> String {
            if src.is_empty() {
                return "-".to_owned();
            }
            let mut v = src.to_vec();
            v.sort_by(f32::total_cmp);
            let idx = (((v.len() - 1) as f32) * p).round() as usize;
            format!("{:.2}", v[idx.min(v.len() - 1)])
        };
        println!(
            "TRACE_PERF_SUMMARY samples={} ui_med_ms={} ui_p95_ms={} ui_p99_ms={} cpu_gl_med={} cpu_gl_p95={} cpu_gl_p99={} gpu_gl_med={} gpu_gl_p95={}",
            self.ui_ms.len(),
            pct(&self.ui_ms, 0.50),
            pct(&self.ui_ms, 0.95),
            pct(&self.ui_ms, 0.99),
            pct(&self.cpu_gl_ms, 0.50),
            pct(&self.cpu_gl_ms, 0.95),
            pct(&self.cpu_gl_ms, 0.99),
            pct(&self.gpu_gl_ms, 0.50),
            pct(&self.gpu_gl_ms, 0.95),
        );
    }
}

pub fn parse_quality_str(raw: &str) -> Option<QualityMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" => Some(QualityMode::Auto),
        "best" => Some(QualityMode::BestAvailable),
        "datasaver" | "data" => Some(QualityMode::DataSaver),
        "batterysaver" | "battery" => Some(QualityMode::BatterySaver),
        "hls" => Some(QualityMode::Hls),
        s => {
            if let Some(h_str) = s.strip_suffix('p')
                && let Ok(height) = h_str.parse::<u64>()
            {
                return Some(QualityMode::Manual { height, fps: None });
            }
            if let Some((h_str, f_str)) = s.split_once('p')
                && let (Ok(height), Ok(fps)) = (h_str.parse::<u64>(), f_str.parse::<u64>())
            {
                return Some(QualityMode::Manual {
                    height,
                    fps: Some(fps),
                });
            }
            None
        }
    }
}

pub fn initial_quality_env() -> QualityMode {
    std::env::var("YT_QUALITY")
        .ok()
        .and_then(|v| parse_quality_str(&v))
        .unwrap_or(QualityMode::Auto)
}

#[derive(Debug, Clone)]
pub struct BenchStep {
    pub at_secs: f64,
    pub op: String,
    pub arg: Option<String>,
}

pub fn bench_steps_env() -> Vec<BenchStep> {
    let Ok(raw) = std::env::var("YT_BENCH") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let mut parts = item.splitn(3, ':');
        if let (Some(op), Some(at_str)) = (parts.next(), parts.next())
            && let Ok(at_secs) = at_str.parse::<f64>()
            && at_secs.is_finite()
        {
            out.push(BenchStep {
                at_secs,
                op: op.to_ascii_lowercase(),
                arg: parts.next().map(str::to_owned),
            });
        }
    }
    out.sort_by(|a, b| a.at_secs.total_cmp(&b.at_secs));
    out
}

pub fn hwdec_env() -> Option<String> {
    std::env::var("YT_HWDEC")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub fn codec_filter_env() -> Option<&'static str> {
    static V: OnceLock<Option<String>> = OnceLock::new();
    V.get_or_init(|| {
        std::env::var("YT_CODEC")
            .ok()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
    })
    .as_deref()
}

pub fn interp_env() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var_os("YT_INTERP").is_some())
}

pub fn stats_env() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var_os("YT_STATS").is_some())
}

pub fn buffer_profile_env() -> BufferProfile {
    static V: OnceLock<BufferProfile> = OnceLock::new();
    *V.get_or_init(|| {
        match std::env::var("YT_BUFFER")
            .ok()
            .as_deref()
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("low" | "lowlatency" | "low_latency" | "low-latency") => BufferProfile::LowLatency,
            Some("unstable") => BufferProfile::Unstable,
            Some("memory" | "memorysaver" | "memory_saver" | "memory-saver" | "lowmem") => {
                BufferProfile::MemorySaver
            }
            _ => BufferProfile::Balanced,
        }
    })
}

pub fn power_mode_env() -> PowerMode {
    static V: OnceLock<PowerMode> = OnceLock::new();
    *V.get_or_init(|| {
        match std::env::var("YT_POWER")
            .ok()
            .as_deref()
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("battery" | "batterysaver" | "battery_saver" | "battery-saver") => {
                PowerMode::BatterySaver
            }
            Some("max" | "performance" | "maxperformance" | "max_performance") => {
                PowerMode::MaxPerformance
            }
            _ => PowerMode::Balanced,
        }
    })
}

pub fn quality_env_set() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var_os("YT_QUALITY").is_some())
}

pub fn buffer_env_set() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var_os("YT_BUFFER").is_some())
}

fn shot_secs_env() -> f64 {
    static V: OnceLock<f64> = OnceLock::new();
    *V.get_or_init(|| {
        std::env::var("YT_SHOT_SECS")
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|&v| v.is_finite() && v >= 1.0)
            .unwrap_or(5.0)
    })
}

pub fn log_mpv_message(prefix: &str, level: &str, text: &str) {
    if matches!(level, "fatal" | "error" | "warn")
        || prefix.contains("ao")
        || prefix.contains("stream")
        || text.contains("audio")
    {
        let clean = crate::error::sanitize_log_text(text.trim_end(), 360);
        if clean.is_empty() {
            return;
        }
        if matches!(level, "fatal" | "error") {
            crate::platform::logging::log_error(&format!("mpv/{prefix}: {clean}"));
        } else if level == "warn" {
            crate::platform::logging::log_warn(&format!("mpv/{prefix}: {clean}"));
        } else if trace_enabled() {
            crate::platform::logging::log_info(&format!("mpv/{prefix}: {clean}"));
        }
        if cfg!(debug_assertions) || trace_enabled() || matches!(level, "fatal" | "error") {
            eprintln!("MPV[{prefix}/{level}]: {clean}");
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn print_trace_sample(
    status: &PlaybackStatus,
    render_fps: f32,
    ui_fps: f32,
    cpu_gl_ms: f32,
    gpu_gl_ms: Option<f32>,
    recovery_attempts: u32,
    net: &NetTelemetry,
    abr_note: Option<&str>,
) {
    let gpu_txt = gpu_gl_ms.map_or_else(|| "-".to_owned(), |ms| format!("{ms:.2}"));
    let mib = 1024.0 * 1024.0;
    println!(
        "TRACE t={:.2}s phase={} render_fps={:.1} ui_fps={:.1} vf_fps={:.1} cpu_gl_ms={:.2} gpu_gl_ms={gpu_txt} avsync={:+.1}ms size={}x{} pix={} hw={} ao={} aid={} acodec={} cache={:.2}s net={:.0}kbps buf={} drops={}/{} rec={} est_kbps={:.0} rtt={:.0}ms http_mb={:.2}+{:.2}/{:.0} chunks={}k/{}k act={}/{} hits={}/{} dl_mb={:.2} cons_mb={:.2} disc_mb={:.2} retries={} refreshes={} rebuf={}/{:.1}s prof={} abr={}",
        status.time_pos,
        status.phase.label(),
        render_fps,
        ui_fps,
        status.fps,
        cpu_gl_ms,
        status.avsync_ms,
        status.width,
        status.height,
        if status.pixel_format.is_empty() {
            "-"
        } else {
            &status.pixel_format
        },
        status.hwdec_current,
        status.ao,
        status.aid,
        status.audio_codec,
        status.cache_secs,
        status.cache_kbps,
        status.buffering,
        status.drop_frames,
        status.decoder_drops,
        recovery_attempts,
        net.est_bps / 1000.0,
        net.rtt_ms,
        net.video_buf_bytes as f64 / mib,
        net.audio_buf_bytes as f64 / mib,
        net.http_budget_bytes as f64 / mib,
        net.last_video_chunk_bytes / 1024,
        net.last_audio_chunk_bytes / 1024,
        net.active_downloads,
        net.pending_requests,
        net.cache_hits,
        net.cache_misses,
        net.downloaded_bytes as f64 / mib,
        net.consumed_bytes as f64 / mib,
        net.discarded_bytes as f64 / mib,
        net.retry_count,
        net.url_refresh_count,
        net.rebuffer_count,
        net.rebuffer_ms as f64 / 1000.0,
        net.profile.label(),
        abr_note.unwrap_or("off"),
    );
}

pub struct ShotContext<'a> {
    pub route_debug: String,
    pub feed_cards: usize,
    pub search_cards: usize,
    pub comments: usize,
    pub caption_cues: usize,
    pub sponsor_segments: usize,
    pub status: &'a PlaybackStatus,
    pub render_fps: f32,
    pub last_render_ms: f32,
    pub gpu_gl_ms: Option<f32>,
    pub recovery_attempts: u32,
    pub net: &'a NetTelemetry,
    pub error: Option<&'a str>,
    pub started_at: Instant,
    pub is_watch: bool,
    pub is_feed: bool,
    pub is_search: bool,
    pub library_ready: bool,
}

pub fn maybe_capture_shot(ctx: &egui::Context, shot_requested: &mut bool, s: ShotContext<'_>) {
    if *shot_requested {
        return;
    }
    let Some(path) = shot_path() else {
        return;
    };
    let ready = if s.is_watch {
        s.status.time_pos >= shot_secs_env()
            || s.error.is_some()
            || s.started_at.elapsed() >= Duration::from_secs(25)
    } else if s.is_feed {
        (s.feed_cards > 0 && s.started_at.elapsed() >= Duration::from_secs(4))
            || s.started_at.elapsed() >= Duration::from_secs(12)
    } else if s.is_search {
        (s.search_cards > 0 && s.started_at.elapsed() >= Duration::from_secs(4))
            || s.started_at.elapsed() >= Duration::from_secs(12)
    } else {
        // Let remote thumbnails settle when an explicit review delay is requested.
        let delay = if std::env::var_os("YT_SHOT_SECS").is_some() {
            shot_secs_env().min(25.0)
        } else {
            0.6
        };
        s.library_ready && s.started_at.elapsed().as_secs_f64() >= delay
    };
    if !ready {
        return;
    }

    *shot_requested = true;
    let gpu_txt = s
        .gpu_gl_ms
        .map_or_else(|| "-".to_owned(), |ms| format!("{ms:.2}"));
    let mib = 1024.0 * 1024.0;
    println!(
        "SHOT_STATUS route={} phase={} cards={}/{} comments={} subs={} sb={} time_pos={:.2}/{:.2} size={}x{} pix={} render_fps={:.1} vf_fps={:.1} cpu_gl_ms={:.2} gpu_gl_ms={gpu_txt} avsync={:+.1}ms codec={} hwdec={} ao={} aid={} acodec={} cache={:.2}s net_kbps={:.0} buffering={} drops={}/{} rec={} est_kbps={:.0} rtt={:.0}ms dl_mb={:.2} cons_mb={:.2} disc_mb={:.2} hits={}/{} retries={} refresh={} rebuf={}/{}ms prof={} err={:?}",
        s.route_debug,
        s.status.phase.label(),
        s.feed_cards,
        s.search_cards,
        s.comments,
        s.caption_cues,
        s.sponsor_segments,
        s.status.time_pos,
        s.status.duration,
        s.status.width,
        s.status.height,
        if s.status.pixel_format.is_empty() {
            "-"
        } else {
            &s.status.pixel_format
        },
        s.render_fps,
        s.status.fps,
        s.last_render_ms,
        s.status.avsync_ms,
        s.status.video_codec,
        s.status.hwdec_current,
        s.status.ao,
        s.status.aid,
        s.status.audio_codec,
        s.status.cache_secs,
        s.status.cache_kbps,
        s.status.buffering,
        s.status.drop_frames,
        s.status.decoder_drops,
        s.recovery_attempts,
        s.net.est_bps / 1000.0,
        s.net.rtt_ms,
        s.net.downloaded_bytes as f64 / mib,
        s.net.consumed_bytes as f64 / mib,
        s.net.discarded_bytes as f64 / mib,
        s.net.cache_hits,
        s.net.cache_misses,
        s.net.retry_count,
        s.net.url_refresh_count,
        s.net.rebuffer_count,
        s.net.rebuffer_ms,
        s.net.profile.label(),
        s.error
    );
    let c = ctx.clone();
    ctx.request_screenshot(move |img| {
        let [w, h] = img.size;
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        ppm.reserve(w * h * 3);
        for px in &img.pixels {
            ppm.extend_from_slice(&[px.r(), px.g(), px.b()]);
        }
        let _ = std::fs::write(Path::new(path), ppm);
        c.send_viewport_cmd(egui::ViewportCommand::Close);
        c.request_repaint();
    });
}

pub fn run_probe(input: &str) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio init: {e}"))?;
    let api = InnerTubeSession::new(Session::load());
    rt.block_on(async {
        let resolved = resolve_query(&api, input).await?;
        if !resolved.search_hits.is_empty() {
            println!("Search results for \"{input}\":");
            for (i, h) in resolved.search_hits.iter().enumerate() {
                println!(
                    "  {}. [{}] {} — {} ({})",
                    i + 1,
                    h.id,
                    h.title,
                    h.channel,
                    h.duration
                );
            }
        }
        let s = &resolved.streams;
        println!(
            "\nResolved /player streams for videoId={} ({} — {}):",
            s.video_id, s.title, s.author
        );
        println!("Video streams ({} unciphered):", s.videos.len());
        for v in s.videos.iter().take(6) {
            println!(
                "  itag {:>3} | {:<5} | {}x{} @ {}fps | {} kbps",
                v.itag,
                v.codec,
                v.width,
                v.height,
                v.fps,
                v.bitrate / 1000
            );
        }
        println!("Audio streams ({} unciphered):", s.audios.len());
        for a in s.audios.iter().take(4) {
            println!(
                "  itag {:>3} | {:<5} | {} kbps",
                a.itag,
                a.codec,
                a.bitrate / 1000
            );
        }
        println!(
            "HLS manifest: {} | Captions: {}",
            if s.hls_manifest_url.is_some() {
                "present"
            } else {
                "none"
            },
            s.captions.len()
        );

        println!("\nReachability probe:");
        if let Some(v) = pick_video(s, 2160) {
            println!(
                "  {}",
                probe_bytes(
                    &api.http,
                    &format!("Video itag {}", v.itag),
                    &v.url,
                    &s.playback_ua
                )
                .await?
            );
        }
        if let Some(a) = pick_audio(s) {
            println!(
                "  {}",
                probe_bytes(
                    &api.http,
                    &format!("Audio itag {}", a.itag),
                    &a.url,
                    &s.playback_ua
                )
                .await?
            );
        }
        Ok(())
    })
}
