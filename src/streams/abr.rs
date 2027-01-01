use std::time::{Duration, Instant};

use crate::api::PlayerStreams;
use crate::streams::quality::{HwProfile, QualityMode};

const DOWNGRADE_COOLDOWN: Duration = Duration::from_secs(8);
const UPGRADE_COOLDOWN: Duration = Duration::from_secs(18);
const SUSTAINED_LOW_WINDOW: Duration = Duration::from_secs(2);
const SUSTAINED_UPGRADE_WINDOW: Duration = Duration::from_secs(4);
const DOWNGRADE_BW_SAFETY: f64 = 0.78;
const UPGRADE_BW_HEADROOM: f64 = 1.65;
const MIN_BW_BYTES: u64 = 256 * 1024;
const MIN_UPGRADE_BYTES: u64 = 512 * 1024;
const DROP_BURST_THRESHOLD: u64 = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct AbrInputs {
    pub mode: QualityMode,
    /// Ineligible for ABR decisions: the caller reports a broadcast that is
    /// NOT confirmed finite media (active, upcoming or ambiguous). The
    /// historical name is kept; since D4B.3 the production composition site
    /// (`YtApp::evaluate_abr`) passes `!is_finite_media(&streams)` so a
    /// completed/archived broadcast participates in adaptation like an
    /// ordinary finite video, while an active livestream stays excluded.
    /// This field is an eligibility flag only — the decision algorithm,
    /// thresholds, cooldowns and windows below are unchanged by it.
    pub is_live: bool,
    pub paused: bool,
    /// FP4.4: true while a same-video recovery reload is in flight (phase `Recovering`).
    /// The controller holds all decisions but RETAINS its starvation window so that
    /// sustained poor connectivity which fails reads (slow-drip rotation / idle
    /// deadlines -> `StreamFailure::Io` -> recovery) still downgrades after the reload
    /// completes instead of looping same-quality recoveries with a reset window.
    /// Distinguished from `paused` (a user halt), which invalidates the window.
    pub recovery_hold: bool,
    pub hw: HwProfile,
    /// FP4.7: the currently playing stream's advertised quality tier (the value
    /// recorded in `current_quality_tier`, not the physical decoded height).
    pub current_height: u64,
    pub current_media_bps: u64,
    pub audio_bps: u64,
    pub est_bps: f64,
    pub speed: f64,
    pub cache_secs: f64,
    pub rebuffer_count: u32,
    pub decoder_drops: i64,
    pub drop_frames: i64,
    pub hwdec_fallbacks: u32,
    pub downloaded_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbrDecision {
    Switch {
        /// FP4.7: the advertised quality tier to switch to.
        target_height: u64,
        is_upgrade: bool,
        reason: &'static str,
    },
}

/// Hysteresis- and cooldown-guarded ABR controller for progressive byte-range streams.
///
/// Active only in [`QualityMode::Auto`]; switching representations reloads `libmpv` at the
/// current timestamp, so conservative margins and cooldowns prevent ping-ponging.
#[derive(Debug, Default)]
pub struct AbrController {
    last_switch: Option<Instant>,
    low_since: Option<Instant>,
    stable_since: Option<Instant>,
    drop_windows: u8,
    last_drops: u64,
    last_rebuffers: u32,
    has_baseline_drops: bool,
    downgraded: bool,
}

impl AbrController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset_for_video(&mut self) {
        *self = Self::default();
    }

    pub fn evaluate(
        &mut self,
        streams: &PlayerStreams,
        inputs: &AbrInputs,
        now: Instant,
    ) -> Option<AbrDecision> {
        if inputs.mode != QualityMode::Auto
            || inputs.is_live
            || inputs.paused
            || inputs.current_height == 0
            || streams.videos.is_empty()
        {
            self.low_since = None;
            self.stable_since = None;
            return None;
        }
        if inputs.recovery_hold {
            // FP4.4 (sustained poor connectivity): a same-video recovery reload is a
            // transient machinery state, not evidence of usable network. Hold all
            // decisions but retain the starvation window — resetting it here let
            // poor-network playback that fails reads loop same-quality recoveries
            // indefinitely (the observed "Auto downgrades on some videos but not on
            // others" inconsistency), because each reload restarted the 2 s window
            // before the next failure interrupted it again. The first evaluation after
            // the reload completes can then downgrade immediately.
            return None;
        }

        let total_drops =
            (inputs.decoder_drops.max(0) as u64).saturating_add(inputs.drop_frames.max(0) as u64);
        if self.has_baseline_drops {
            let delta_drops = total_drops.saturating_sub(self.last_drops);
            if delta_drops >= DROP_BURST_THRESHOLD && inputs.current_height > 720 {
                self.drop_windows = self.drop_windows.saturating_add(1);
            } else {
                self.drop_windows = 0;
            }
        } else {
            self.has_baseline_drops = true;
        }
        self.last_drops = total_drops;

        let rebufs_since_switch = inputs.rebuffer_count.saturating_sub(self.last_rebuffers);
        let speed = inputs.speed.clamp(0.5, 2.0);
        let tiers = collect_height_tiers(streams, inputs.hw, inputs.audio_bps, speed);
        if tiers.len() < 2 {
            return None;
        }

        let has_bw = inputs.downloaded_bytes >= MIN_BW_BYTES && inputs.est_bps >= 50_000.0;
        let current_req = (inputs.current_media_bps as f64) * speed;
        let bw_starved = has_bw && current_req > inputs.est_bps * 0.90 && inputs.cache_secs < 4.0;
        if bw_starved {
            self.low_since.get_or_insert(now);
        } else {
            self.low_since = None;
        }
        let sustained_low = self
            .low_since
            .is_some_and(|t| now.duration_since(t) >= SUSTAINED_LOW_WINDOW);
        let hw_overload =
            (inputs.hwdec_fallbacks > 0 && inputs.current_height > 1080) || self.drop_windows >= 3;
        let emergency_rebuf = rebufs_since_switch >= 2 && inputs.cache_secs < 1.5;
        let downgrade_cooldown_ok = self
            .last_switch
            .is_none_or(|t| now.duration_since(t) >= DOWNGRADE_COOLDOWN);

        if (downgrade_cooldown_ok && (sustained_low || hw_overload)) || emergency_rebuf {
            let lower: Vec<(u64, f64)> = tiers
                .iter()
                .copied()
                .filter(|&(h, _)| {
                    h < inputs.current_height && (inputs.hwdec_fallbacks == 0 || h <= 1080)
                })
                .collect();
            if let Some(&(lowest_h, _)) = lower.first() {
                let target_height = if has_bw && !hw_overload {
                    lower
                        .iter()
                        .rev()
                        .find(|&&(_, req)| req <= inputs.est_bps * DOWNGRADE_BW_SAFETY)
                        .map_or(lowest_h, |&(h, _)| h)
                } else {
                    // Step one tier down (or directly into <=1080p on software fallback).
                    lower.last().map_or(lowest_h, |&(h, _)| h)
                };
                let reason = if emergency_rebuf {
                    "repeated rebuffering"
                } else if hw_overload {
                    "decoder frame drops"
                } else {
                    "low network throughput"
                };
                self.last_switch = Some(now);
                self.last_rebuffers = inputs.rebuffer_count;
                self.low_since = None;
                self.stable_since = None;
                self.drop_windows = 0;
                self.downgraded = true;
                return Some(AbrDecision::Switch {
                    target_height,
                    is_upgrade: false,
                    reason,
                });
            }
        }

        let upgrade_cooldown_ok = self
            .last_switch
            .is_none_or(|t| now.duration_since(t) >= UPGRADE_COOLDOWN);
        if self.downgraded
            && upgrade_cooldown_ok
            && rebufs_since_switch == 0
            && !bw_starved
            && self.drop_windows == 0
            && inputs.cache_secs >= 10.0
            && inputs.downloaded_bytes >= MIN_UPGRADE_BYTES
            && inputs.est_bps >= 100_000.0
        {
            let max_allowed = if inputs.hwdec_fallbacks > 0 {
                1080
            } else {
                2160
            };
            if let Some(&(next_h, next_req)) = tiers
                .iter()
                .find(|&&(h, _)| h > inputs.current_height && h <= max_allowed)
                && next_req * UPGRADE_BW_HEADROOM <= inputs.est_bps
            {
                let start = *self.stable_since.get_or_insert(now);
                if now.duration_since(start) >= SUSTAINED_UPGRADE_WINDOW {
                    self.last_switch = Some(now);
                    self.last_rebuffers = inputs.rebuffer_count;
                    self.stable_since = None;
                    if let Some(&(max_h, _)) = tiers.last()
                        && next_h >= max_h.min(max_allowed)
                    {
                        self.downgraded = false;
                    }
                    return Some(AbrDecision::Switch {
                        target_height: next_h,
                        is_upgrade: true,
                        reason: "sustained bandwidth surplus",
                    });
                }
                return None;
            }
        }
        self.stable_since = None;
        None
    }
}

fn collect_height_tiers(
    streams: &PlayerStreams,
    hw: HwProfile,
    audio_bps: u64,
    speed: f64,
) -> Vec<(u64, f64)> {
    // FP4.7: tiers are advertised quality tiers (aspect-ratio independent) —
    // `AbrInputs::current_height` and `AbrDecision::Switch::target_height` are
    // tiers as well, so comparisons stay consistent end to end.
    let (hw_max_h, hw_max_fps) = match hw {
        HwProfile::HwSupported => (2160, 60),
        HwProfile::SoftwareOnly => (1080, 30),
    };
    let mut tiers: Vec<(u64, f64)> = Vec::new();
    for v in streams
        .videos
        .iter()
        .filter(|v| v.quality_tier <= hw_max_h && v.fps <= hw_max_fps)
    {
        let req = (v.bitrate.saturating_add(audio_bps) as f64) * speed;
        if let Some(existing) = tiers.iter_mut().find(|(h, _)| *h == v.quality_tier) {
            if req < existing.1 {
                existing.1 = req;
            }
        } else {
            tiers.push((v.quality_tier, req));
        }
    }
    tiers.sort_by_key(|&(h, _)| h);
    tiers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{DynamicRange, MediaFormat};

    fn sample_streams() -> PlayerStreams {
        let mk = |h: u64, bps: u64| MediaFormat {
            itag: h,
            is_video: true,
            url: format!("https://example.com/{h}.mp4"),
            codec: "vp9".to_owned(),
            bitrate: bps,
            width: h * 16 / 9,
            height: h,
            quality_tier: h,
            fps: 60,
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 8,
            content_length: Some(10_000_000),
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
        };
        PlayerStreams {
            video_id: "test".to_owned(),
            title: "Test".to_owned(),
            author: "Tester".to_owned(),
            videos: vec![
                mk(480, 900_000),
                mk(720, 2_200_000),
                mk(1080, 4_500_000),
                mk(2160, 18_000_000),
            ],
            audios: Vec::new(),
            hls_manifest_url: None,
            is_live: false,
            is_active_live: false,
            is_upcoming: false,
            is_live_dvr_enabled: false,
            playback_ua: "ua".to_owned(),
            captions: Vec::new(),
            translation_languages: Vec::new(),
        }
    }

    fn base_inputs() -> AbrInputs {
        AbrInputs {
            mode: QualityMode::Auto,
            is_live: false,
            paused: false,
            recovery_hold: false,
            hw: HwProfile::HwSupported,
            current_height: 2160,
            current_media_bps: 18_128_000,
            audio_bps: 128_000,
            est_bps: 8_000_000.0,
            speed: 1.0,
            cache_secs: 2.5,
            rebuffer_count: 0,
            decoder_drops: 0,
            drop_frames: 0,
            hwdec_fallbacks: 0,
            downloaded_bytes: 1_000_000,
        }
    }

    #[test]
    fn manual_modes_never_adapt_and_downgrade_requires_sustained_window() {
        let streams = sample_streams();
        let t0 = Instant::now();
        let mut abr = AbrController::new();
        let mut manual = base_inputs();
        manual.mode = QualityMode::Manual {
            height: 2160,
            fps: Some(60),
        };
        assert_eq!(abr.evaluate(&streams, &manual, t0), None);
        assert_eq!(
            abr.evaluate(&streams, &manual, t0 + Duration::from_secs(5)),
            None
        );

        let low = base_inputs();
        assert_eq!(abr.evaluate(&streams, &low, t0), None);
        assert_eq!(
            abr.evaluate(&streams, &low, t0 + Duration::from_secs(1)),
            None
        );
        // After >=2s sustained low throughput at 8 Mbps, safety margin (0.78*8M = 6.24M) picks 1080p.
        assert_eq!(
            abr.evaluate(&streams, &low, t0 + Duration::from_secs(3)),
            Some(AbrDecision::Switch {
                target_height: 1080,
                is_upgrade: false,
                reason: "low network throughput",
            })
        );
    }

    #[test]
    fn recovery_cycles_retain_the_starvation_window_for_post_recovery_downgrade() {
        let streams = sample_streams();
        let t0 = Instant::now();
        let mut abr = AbrController::new();
        let mut low = base_inputs();
        low.est_bps = 6_000_000.0;
        // Starved while playing: the 2s window arms at t0.
        assert_eq!(abr.evaluate(&streams, &low, t0), None);

        // FP4.4: sustained poor connectivity fails the reads (slow-drip rotation / idle
        // deadline -> StreamFailure::Io) and playback enters recovery reloads. Those
        // evaluations hold decisions...
        let mut recovering = low.clone();
        recovering.recovery_hold = true;
        assert_eq!(
            abr.evaluate(&streams, &recovering, t0 + Duration::from_secs(1)),
            None
        );
        assert_eq!(
            abr.evaluate(&streams, &recovering, t0 + Duration::from_secs(4)),
            None
        );

        // ...but the window is retained, so the first post-recovery evaluation downgrades
        // immediately instead of restarting the 2s clock (0.78*6M = 4.68M picks 1080p).
        assert_eq!(
            abr.evaluate(&streams, &low, t0 + Duration::from_secs(5)),
            Some(AbrDecision::Switch {
                target_height: 1080,
                is_upgrade: false,
                reason: "low network throughput",
            })
        );
    }

    #[test]
    fn user_pause_still_invalidates_the_starvation_window() {
        let streams = sample_streams();
        let t0 = Instant::now();
        let mut abr = AbrController::new();
        let low = base_inputs();
        // Window arms at t0.
        assert_eq!(abr.evaluate(&streams, &low, t0), None);

        // The user pauses: the window resets (a stale starvation start must never fire a
        // downgrade minutes later after an unpause on a recovered link).
        let mut paused = low.clone();
        paused.paused = true;
        assert_eq!(
            abr.evaluate(&streams, &paused, t0 + Duration::from_secs(1)),
            None
        );

        // Unpause still starved: the window must re-arm from the resume, not from t0.
        assert_eq!(
            abr.evaluate(&streams, &low, t0 + Duration::from_secs(5)),
            None
        );
        assert_eq!(
            abr.evaluate(&streams, &low, t0 + Duration::from_secs(7)),
            Some(AbrDecision::Switch {
                target_height: 1080,
                is_upgrade: false,
                reason: "low network throughput",
            })
        );
    }

    #[test]
    fn respects_cooldown_hysteresis_and_conservative_stepwise_upgrade() {
        let streams = sample_streams();
        let t0 = Instant::now();
        let mut abr = AbrController::new();
        let mut inp = base_inputs();
        inp.est_bps = 3_500_000.0;
        assert_eq!(abr.evaluate(&streams, &inp, t0), None);
        let d1 = abr.evaluate(&streams, &inp, t0 + Duration::from_secs(3));
        assert_eq!(
            d1,
            Some(AbrDecision::Switch {
                target_height: 720,
                is_upgrade: false,
                reason: "low network throughput",
            })
        );

        // High bandwidth arrives immediately, but upgrade cooldown (<18s) suppresses oscillation.
        inp.current_height = 720;
        inp.current_media_bps = 2_328_000;
        inp.cache_secs = 14.0;
        inp.est_bps = 40_000_000.0;
        assert_eq!(
            abr.evaluate(&streams, &inp, t0 + Duration::from_secs(10)),
            None
        );

        // After 18s cooldown, begins sustained 4s upgrade stability window, then steps 720 -> 1080p.
        let t_cool = t0 + Duration::from_secs(22);
        assert_eq!(abr.evaluate(&streams, &inp, t_cool), None);
        assert_eq!(
            abr.evaluate(&streams, &inp, t_cool + Duration::from_secs(2)),
            None
        );
        assert_eq!(
            abr.evaluate(&streams, &inp, t_cool + Duration::from_secs(5)),
            Some(AbrDecision::Switch {
                target_height: 1080,
                is_upgrade: true,
                reason: "sustained bandwidth surplus",
            })
        );
    }
}
