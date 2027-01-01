use std::collections::BTreeSet;

use crate::api::{MediaFormat, PlayerStreams, normalize_fps};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum QualityMode {
    #[default]
    Auto,
    BestAvailable,
    DataSaver,
    BatterySaver,
    Manual {
        height: u64,
        fps: Option<u64>,
    },
    Hls,
}

impl QualityMode {
    pub fn label(self) -> String {
        match self {
            Self::Auto => "Auto".to_owned(),
            Self::BestAvailable => "Best".to_owned(),
            Self::DataSaver => "Data Saver".to_owned(),
            Self::BatterySaver => "Battery".to_owned(),
            Self::Manual {
                height,
                fps: Some(fps),
            } => format!("{height}p{fps}"),
            Self::Manual { height, fps: None } => format!("{height}p"),
            Self::Hls => "HLS".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HwProfile {
    HwSupported,
    SoftwareOnly,
}

/// WIN-FP4-LIVE-001: an active live broadcast must play its live HLS manifest. Every
/// progressive adaptive URL YouTube returns for an ongoing broadcast is a finite
/// resolve-time snapshot of the DVR window — mpv reaches the snapshot's end seconds
/// after load and fires `eof-reached`, which the app then misclassified as completion.
/// The manifest's playlist keeps advancing with the broadcast, so while `is_active_live`
/// holds and a manifest exists, it is the correct format for every quality mode.
pub fn live_uses_hls(streams: &PlayerStreams) -> bool {
    streams.is_active_live && streams.hls_manifest_url.is_some()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTrackChoice {
    pub lang: String,
    pub label: String,
    pub is_default: bool,
}

#[cfg(test)]
pub fn available_tiers(streams: &PlayerStreams) -> Vec<u64> {
    let set: BTreeSet<u64> = streams
        .videos
        .iter()
        .map(|v| v.quality_tier)
        .filter(|&t| t >= 144)
        .collect();
    set.into_iter().rev().collect()
}

/// FP4.2: fallback for a manual quality preference carried over from a previous
/// video onto a newly opened video that cannot satisfy it. Returns `Some(mode)`
/// with the closest available selection when the exact request is missing: the
/// highest available height within the preferred limit (or the lowest height
/// above it when every variant exceeds the preference), with the fps pin
/// dropped so the best fps at that height is used. Returns `None` when the
/// request is not a manual mode, already has an exact match, or no variant can
/// satisfy it — explicit in-video requests keep the strict WIN-FP1-006 error.
pub fn manual_fallback_mode(streams: &PlayerStreams, mode: QualityMode) -> Option<QualityMode> {
    let QualityMode::Manual { height, fps } = mode else {
        return None;
    };
    let variants = available_quality_variants(streams);
    if variants.is_empty() {
        return None;
    }
    if variants.iter().any(|(h, _)| *h == height) {
        let exact = fps.is_none_or(|f| {
            let target = normalize_fps(f);
            variants
                .iter()
                .any(|(h, fps_list)| *h == height && fps_list.contains(&target))
        });
        // Height exists: only an unmatched fps pin falls back (best fps at height).
        return (!exact).then_some(QualityMode::Manual { height, fps: None });
    }
    let target = variants
        .iter()
        .map(|(h, _)| *h)
        .filter(|&h| h <= height)
        .max()
        .unwrap_or_else(|| variants.iter().map(|(h, _)| *h).min().unwrap_or(height));
    (target != height).then_some(QualityMode::Manual {
        height: target,
        fps: None,
    })
}

pub fn available_quality_variants(streams: &PlayerStreams) -> Vec<(u64, Vec<u64>)> {
    let mut map = std::collections::BTreeMap::<u64, BTreeSet<u64>>::new();
    for v in &streams.videos {
        // FP4.7: variants are advertised quality tiers (aspect-ratio independent);
        // tier 0 = unknown, never advertised in the menu.
        if v.quality_tier >= 144 {
            map.entry(v.quality_tier)
                .or_default()
                .insert(normalize_fps(v.fps));
        }
    }
    map.into_iter()
        .rev()
        .map(|(h, fps_set)| (h, fps_set.into_iter().rev().collect()))
        .collect()
}

/// D4D Task B: the advertised tier set of an inventory (the height dimension the quality
/// menu lists; tier 0 = unknown is never advertised, matching
/// [`available_quality_variants`]). fps variants within a tier are deliberately not
/// compared: a recovery that answers with the same heights at different frame rates is an
/// equivalent ladder, not a lost quality.
pub fn advertised_tier_set(streams: &PlayerStreams) -> BTreeSet<u64> {
    streams
        .videos
        .iter()
        .map(|v| v.quality_tier)
        .filter(|&t| t >= 144)
        .collect()
}

/// D4D Task B: the advertised tiers `prev` offers that `next` is missing — the signature of
/// a recovery that answered from a fallback client whose itag set is capped (e.g.
/// IOS_PRODUCER answers at most 1080p H.264 SDR, dropping the 2160p the video was playing
/// from the primary VISIONOS inventory). Empty means `next` loses nothing the user could
/// previously select.
pub fn inventory_lost_tiers(prev: &PlayerStreams, next: &PlayerStreams) -> Vec<u64> {
    let next_tiers = advertised_tier_set(next);
    advertised_tier_set(prev)
        .into_iter()
        .filter(|t| !next_tiers.contains(t))
        .collect()
}

/// D4D Task B: a fresh inventory is a *confirmed restoration* when it keeps every tier the
/// current inventory advertises and adds at least one the current one lacks — valid
/// availability of the previously lost quality is reconfirmed, so the quality menu may
/// list it again. An equal or narrower answer is not a restoration (a genuinely
/// unavailable tier stays unadvertised; a narrower one is never adopted mid-playback).
pub fn inventory_restores_tiers(prev: &PlayerStreams, next: &PlayerStreams) -> bool {
    let prev_tiers = advertised_tier_set(prev);
    let next_tiers = advertised_tier_set(next);
    !prev_tiers.is_empty()
        && next_tiers.len() > prev_tiers.len()
        && next_tiers.is_superset(&prev_tiers)
}

pub fn available_audio_languages(streams: &PlayerStreams) -> Vec<AudioTrackChoice> {
    let mut out = Vec::<AudioTrackChoice>::new();
    for a in &streams.audios {
        let Some(lang) = a.audio_lang.as_ref().filter(|l| !l.is_empty()) else {
            continue;
        };
        if out.iter().any(|existing| existing.lang == *lang) {
            continue;
        }
        out.push(AudioTrackChoice {
            lang: lang.clone(),
            label: a.audio_label.clone().unwrap_or_else(|| lang.clone()),
            is_default: a.is_default_audio,
        });
    }
    out
}

fn hw_codec_rank(codec: &str, hw: HwProfile, battery_mode: bool) -> u8 {
    match (hw, battery_mode, codec) {
        // Software CPU decode & battery saver prefer H.264/VP9 over heavy AV1/10-bit decode.
        (HwProfile::SoftwareOnly, _, "avc1") | (_, true, "avc1") => 3,
        (HwProfile::SoftwareOnly, _, "vp9") | (_, true, "vp9") => 2,
        (HwProfile::SoftwareOnly, _, "av01") | (_, true, "av01") => 1,
        (HwProfile::HwSupported, false, "av01") => 3,
        (HwProfile::HwSupported, false, "vp9") => 2,
        (HwProfile::HwSupported, false, "avc1") => 1,
        _ => 0,
    }
}

pub fn pick_video_for_mode(
    streams: &PlayerStreams,
    mode: QualityMode,
    hw: HwProfile,
) -> Result<Option<&MediaFormat>, String> {
    if matches!(mode, QualityMode::Hls) {
        return Ok(None);
    }
    if streams.videos.is_empty() {
        return Ok(None);
    }

    match mode {
        QualityMode::Manual { height, fps } => {
            // FP4.7: `height` is an advertised quality tier; a 2:1 1080p stream
            // (1920x960) matches the 1080 tier exactly.
            let norm_target = fps.map(normalize_fps);
            let matching: Vec<&MediaFormat> = streams
                .videos
                .iter()
                .filter(|v| {
                    v.quality_tier == height
                        && norm_target.is_none_or(|target| normalize_fps(v.fps) == target)
                })
                .collect();
            if matching.is_empty() {
                let fps_suffix = fps.map_or_else(String::new, |f| format!("@{f}fps"));
                return Err(format!(
                    "requested {height}p{fps_suffix} is unavailable for this video"
                ));
            }
            Ok(matching.into_iter().max_by_key(|v| {
                (
                    normalize_fps(v.fps),
                    hw_codec_rank(&v.codec, hw, false),
                    v.bitrate,
                )
            }))
        }
        QualityMode::BestAvailable => Ok(streams.videos.iter().max_by_key(|v| {
            (
                v.quality_tier,
                v.fps,
                u8::from(v.dynamic_range.is_hdr()),
                v.bit_depth,
                hw_codec_rank(&v.codec, HwProfile::HwSupported, false),
                v.bitrate,
            )
        })),
        QualityMode::DataSaver => {
            let pool: Vec<&MediaFormat> = streams
                .videos
                .iter()
                .filter(|v| v.quality_tier <= 480 && v.fps <= 30)
                .collect();
            let chosen = if !pool.is_empty() {
                pool.into_iter()
                    .min_by_key(|v| (v.bitrate, v.quality_tier, v.fps))
            } else {
                streams
                    .videos
                    .iter()
                    .min_by_key(|v| (v.quality_tier, v.bitrate, v.fps))
            };
            Ok(chosen)
        }
        QualityMode::BatterySaver => {
            let pool: Vec<&MediaFormat> = streams
                .videos
                .iter()
                .filter(|v| v.quality_tier <= 1080 && v.fps <= 30)
                .collect();
            let slice: Vec<&MediaFormat> = if !pool.is_empty() {
                pool
            } else {
                streams.videos.iter().collect()
            };
            Ok(slice.into_iter().max_by_key(|v| {
                (
                    u8::from(!v.dynamic_range.is_hdr()),
                    u8::from(v.bit_depth <= 8),
                    v.quality_tier.min(1080),
                    hw_codec_rank(&v.codec, hw, true),
                    std::cmp::Reverse(v.fps),
                )
            }))
        }
        QualityMode::Auto => {
            let (max_h, max_fps) = match hw {
                HwProfile::HwSupported => (2160, 60),
                HwProfile::SoftwareOnly => (1080, 30),
            };
            let pool: Vec<&MediaFormat> = streams
                .videos
                .iter()
                .filter(|v| v.quality_tier <= max_h && v.fps <= max_fps)
                .collect();
            let slice: Vec<&MediaFormat> = if !pool.is_empty() {
                pool
            } else {
                streams.videos.iter().collect()
            };
            let sw_mode = hw == HwProfile::SoftwareOnly;
            Ok(slice.into_iter().max_by_key(|v| {
                (
                    v.quality_tier,
                    v.fps,
                    if sw_mode {
                        u8::from(v.bit_depth <= 8)
                    } else {
                        1
                    },
                    hw_codec_rank(&v.codec, hw, false),
                    v.bitrate,
                )
            }))
        }
        QualityMode::Hls => Ok(None),
    }
}

/// FP4.7: `max_height` is an advertised quality tier (aspect-ratio
/// independent). Used by the recovery reachability probe and CLI diagnostics.
pub fn pick_video(streams: &PlayerStreams, max_height: u64) -> Option<&MediaFormat> {
    streams
        .videos
        .iter()
        .find(|v| v.quality_tier <= max_height)
        .or_else(|| streams.videos.last())
}

pub fn pick_audio_for_policy<'a>(
    streams: &'a PlayerStreams,
    mode: QualityMode,
    preferred_lang: Option<&str>,
) -> Option<&'a MediaFormat> {
    let lang_matches: Vec<&MediaFormat> = match preferred_lang {
        Some(lang) => streams
            .audios
            .iter()
            .filter(|a| a.audio_lang.as_deref() == Some(lang))
            .collect(),
        None => Vec::new(),
    };
    let pool: Vec<&MediaFormat> = if !lang_matches.is_empty() {
        lang_matches
    } else {
        streams.audios.iter().collect()
    };
    if matches!(mode, QualityMode::DataSaver) {
        pool.into_iter()
            .min_by_key(|a| (a.bitrate, u8::from(a.codec != "opus")))
    } else {
        pool.into_iter().max_by_key(|a| {
            (
                u8::from(a.is_default_audio || preferred_lang.is_some()),
                u8::from(a.codec == "opus"),
                a.bitrate,
            )
        })
    }
}

pub fn pick_audio(streams: &PlayerStreams) -> Option<&MediaFormat> {
    streams.audios.first()
}

#[cfg(test)]
mod tests {
    use crate::api::{DynamicRange, MediaFormat, PlayerStreams};

    use super::*;

    fn vfmt(itag: u64, codec: &str, h: u64, fps: u64, br: u64, dr: DynamicRange) -> MediaFormat {
        MediaFormat {
            itag,
            is_video: true,
            codec: codec.into(),
            width: h * 16 / 9,
            height: h,
            quality_tier: h,
            fps,
            bitrate: br,
            content_length: Some(1_000_000),
            dynamic_range: dr,
            bit_depth: if dr.is_hdr() { 10 } else { 8 },
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: format!("https://example.invalid/{itag}"),
        }
    }

    /// FP4.7: a format with arbitrary physical dimensions and an advertised tier
    /// (exactly what the parsers produce for non-16:9 uploads: the tier comes from
    /// `qualityLabel`/`format_note`, the dimensions stay physical).
    #[allow(clippy::too_many_arguments)]
    fn vfmt_as(
        itag: u64,
        codec: &str,
        w: u64,
        h: u64,
        tier: u64,
        fps: u64,
        br: u64,
        dr: DynamicRange,
    ) -> MediaFormat {
        MediaFormat {
            itag,
            is_video: true,
            codec: codec.into(),
            width: w,
            height: h,
            quality_tier: tier,
            fps,
            bitrate: br,
            content_length: Some(1_000_000),
            dynamic_range: dr,
            bit_depth: if dr.is_hdr() { 10 } else { 8 },
            audio_lang: None,
            audio_label: None,
            is_default_audio: false,
            url: format!("https://example.invalid/{itag}"),
        }
    }

    fn afmt(itag: u64, codec: &str, br: u64, lang: &str, def: bool) -> MediaFormat {
        MediaFormat {
            itag,
            is_video: false,
            codec: codec.into(),
            width: 0,
            height: 0,
            quality_tier: 0,
            fps: 0,
            bitrate: br,
            content_length: Some(200_000),
            dynamic_range: DynamicRange::Sdr,
            bit_depth: 0,
            audio_lang: Some(lang.into()),
            audio_label: Some(lang.to_uppercase()),
            is_default_audio: def,
            url: format!("https://example.invalid/{itag}"),
        }
    }

    #[test]
    fn live_uses_hls_requires_active_broadcast_and_manifest() {
        // WIN-FP4-LIVE-001: an active broadcast with a manifest must use live HLS
        // (progressive URLs are finite resolve-time snapshots of the DVR window).
        let mut s = sample_streams();
        s.is_active_live = true;
        assert!(s.hls_manifest_url.is_some());
        assert!(live_uses_hls(&s));

        // Past-live archive VOD (is_live via the isLiveContent fallback, but no active
        // broadcast): normal VOD semantics — progressive formats remain correct.
        s.is_active_live = false;
        s.is_live = true;
        assert!(!live_uses_hls(&s));

        // Active broadcast without a manifest: nothing to prefer; the progressive
        // fallback and live-aware recovery still apply.
        s.is_live = false;
        s.is_active_live = true;
        s.hls_manifest_url = None;
        assert!(!live_uses_hls(&s));

        // Ordinary VOD: unchanged.
        s.is_active_live = false;
        assert!(!live_uses_hls(&s));
    }

    /// D4D Task B: the IOS_PRODUCER-shaped capped ladder — the fallback client answers with
    /// at most 1080p H.264 SDR, dropping the 2160p tier the primary VISIONOS inventory
    /// carries (the D4B.1-second-pass report: 2160p playback lost 2160p after recovery).
    fn capped_recovery_inventory() -> PlayerStreams {
        let mut s = sample_streams();
        s.videos = vec![
            vfmt(299, "avc1", 1080, 60, 4_500_000, DynamicRange::Sdr),
            vfmt(137, "avc1", 1080, 30, 2_800_000, DynamicRange::Sdr),
            vfmt(135, "avc1", 480, 30, 900_000, DynamicRange::Sdr),
        ];
        s
    }

    #[test]
    fn d4d_inventory_lost_tiers_detects_the_fallback_cap() {
        // B1: the recovery's capped ladder loses exactly the 2160p tier the video was
        // playing with; nothing else is affected.
        let lost = inventory_lost_tiers(&sample_streams(), &capped_recovery_inventory());
        assert_eq!(lost, vec![2160]);

        // The reverse direction (recovering back to the full ladder) loses nothing.
        assert!(inventory_lost_tiers(&capped_recovery_inventory(), &sample_streams()).is_empty());

        // An equal ladder (same tiers, different fps/codec mix) loses nothing: heights
        // are the advertised dimension.
        let mut equal = capped_recovery_inventory();
        equal.videos = vec![vfmt(299, "avc1", 1080, 60, 4_500_000, DynamicRange::Sdr)];
        let mut capped_one = capped_recovery_inventory();
        capped_one.videos = vec![vfmt(137, "avc1", 1080, 30, 2_800_000, DynamicRange::Sdr)];
        assert!(inventory_lost_tiers(&capped_one, &equal).is_empty());

        // Tier 0 (unknown) formats are never advertised and never count as a loss.
        let mut with_unknown = capped_recovery_inventory();
        with_unknown
            .videos
            .push(vfmt(0, "av01", 0, 30, 100_000, DynamicRange::Sdr));
        assert!(inventory_lost_tiers(&equal, &with_unknown).is_empty());

        // An empty fresh inventory loses every previously advertised tier (the set
        // iterates in ascending order).
        let mut empty = sample_streams();
        empty.videos.clear();
        assert_eq!(
            inventory_lost_tiers(&sample_streams(), &empty),
            vec![480, 1080, 2160]
        );
    }

    #[test]
    fn d4d_inventory_restores_tiers_requires_a_strictly_fuller_set() {
        // B3: a recheck that brings back 2160p (and keeps 1080p/480p) is a confirmed
        // restoration.
        assert!(inventory_restores_tiers(
            &capped_recovery_inventory(),
            &sample_streams()
        ));

        // B4: the same capped ladder again (the restriction is genuine right now) is
        // not a restoration.
        assert!(!inventory_restores_tiers(
            &capped_recovery_inventory(),
            &capped_recovery_inventory()
        ));

        // A strictly narrower answer is never adopted mid-playback.
        let mut narrower = capped_recovery_inventory();
        narrower.videos = vec![vfmt(137, "avc1", 1080, 30, 2_800_000, DynamicRange::Sdr)];
        assert!(!inventory_restores_tiers(
            &capped_recovery_inventory(),
            &narrower
        ));

        // A lateral swap that drops one tier and adds another is not a restoration
        // (720p does not bring back 2160p while 480p vanished).
        let mut lateral = capped_recovery_inventory();
        lateral.videos = vec![
            vfmt(299, "avc1", 1080, 60, 4_500_000, DynamicRange::Sdr),
            vfmt(247, "vp9", 720, 30, 1_800_000, DynamicRange::Sdr),
        ];
        assert!(!inventory_restores_tiers(
            &capped_recovery_inventory(),
            &lateral
        ));

        // An empty current inventory has nothing to restore against.
        let mut empty = sample_streams();
        empty.videos.clear();
        assert!(!inventory_restores_tiers(&empty, &sample_streams()));
    }

    fn sample_streams() -> PlayerStreams {
        PlayerStreams {
            video_id: "vid12345678".into(),
            title: "Sample".into(),
            author: "Auth".into(),
            is_live: false,
            is_active_live: false,
            is_upcoming: false,
            is_live_dvr_enabled: false,
            videos: vec![
                vfmt(701, "av01", 2160, 60, 22_000_000, DynamicRange::Hdr10),
                vfmt(313, "vp9", 2160, 30, 15_000_000, DynamicRange::Sdr),
                vfmt(299, "avc1", 1080, 60, 4_500_000, DynamicRange::Sdr),
                vfmt(137, "avc1", 1080, 30, 2_800_000, DynamicRange::Sdr),
                vfmt(399, "av01", 1080, 30, 1_500_000, DynamicRange::Sdr),
                vfmt(135, "avc1", 480, 30, 900_000, DynamicRange::Sdr),
                vfmt(397, "av01", 480, 30, 500_000, DynamicRange::Sdr),
            ],
            audios: vec![
                afmt(251, "opus", 160_000, "en", true),
                afmt(252, "opus", 160_000, "es", false),
                afmt(249, "opus", 52_000, "en", true),
            ],
            hls_manifest_url: Some("https://example.invalid/m.m3u8".into()),
            captions: Vec::new(),
            translation_languages: Vec::new(),
            playback_ua: "UA".into(),
        }
    }

    #[test]
    fn quality_modes_and_strict_manual_selection_behave_cleanly() {
        let s = sample_streams();

        // Hardware Auto picks 4K60 AV1; SoftwareAuto avoids 4K60 AV1 and chooses 1080p30 H.264.
        assert_eq!(
            pick_video_for_mode(&s, QualityMode::Auto, HwProfile::HwSupported)
                .unwrap()
                .unwrap()
                .itag,
            701
        );
        assert_eq!(
            pick_video_for_mode(&s, QualityMode::Auto, HwProfile::SoftwareOnly)
                .unwrap()
                .unwrap()
                .itag,
            137
        );

        // BatterySaver avoids 10-bit HDR and prefers 8-bit 1080p30 H.264; DataSaver picks lowest <=480p.
        assert_eq!(
            pick_video_for_mode(&s, QualityMode::BatterySaver, HwProfile::HwSupported)
                .unwrap()
                .unwrap()
                .itag,
            137
        );
        assert_eq!(
            pick_video_for_mode(&s, QualityMode::DataSaver, HwProfile::HwSupported)
                .unwrap()
                .unwrap()
                .itag,
            397
        );

        // Strict Manual never silently downgrades missing 1440p or 720p.
        assert!(
            pick_video_for_mode(
                &s,
                QualityMode::Manual {
                    height: 1440,
                    fps: None
                },
                HwProfile::HwSupported
            )
            .is_err()
        );
        assert_eq!(
            pick_video_for_mode(
                &s,
                QualityMode::Manual {
                    height: 1080,
                    fps: Some(60)
                },
                HwProfile::HwSupported
            )
            .unwrap()
            .unwrap()
            .itag,
            299
        );

        // Audio policy selects Spanish track or low-bitrate DataSaver audio cleanly.
        assert_eq!(
            pick_audio_for_policy(&s, QualityMode::Auto, Some("es"))
                .unwrap()
                .itag,
            252
        );
        assert_eq!(
            pick_audio_for_policy(&s, QualityMode::DataSaver, None)
                .unwrap()
                .itag,
            249
        );
        assert_eq!(available_quality_variants(&s)[0], (2160, vec![60, 30]));
    }

    #[test]
    fn manual_2160p60_matches_normalized_59fps_and_rejects_30fps_only() {
        let mut s = sample_streams();
        s.videos.retain(|v| v.height != 2160);
        s.videos
            .push(vfmt(701, "av01", 2160, 59, 22_000_000, DynamicRange::Sdr));
        assert_eq!(available_quality_variants(&s)[0], (2160, vec![60]));
        assert_eq!(
            pick_video_for_mode(
                &s,
                QualityMode::Manual {
                    height: 2160,
                    fps: Some(60)
                },
                HwProfile::HwSupported
            )
            .unwrap()
            .unwrap()
            .itag,
            701
        );

        s.videos.clear();
        s.videos
            .push(vfmt(313, "vp9", 2160, 30, 15_000_000, DynamicRange::Sdr));
        assert!(
            pick_video_for_mode(
                &s,
                QualityMode::Manual {
                    height: 2160,
                    fps: Some(60)
                },
                HwProfile::HwSupported
            )
            .is_err()
        );
    }

    #[test]
    fn manual_fallback_picks_highest_variant_within_preferred_limit() {
        // FP4.2: a 2160p60 preference carried onto a 1080p-max video must fall
        // back to 1080p (highest available within the limit) instead of erroring.
        let mut s = sample_streams();
        s.videos.retain(|v| v.height <= 1080);
        let fallback = manual_fallback_mode(
            &s,
            QualityMode::Manual {
                height: 2160,
                fps: Some(60),
            },
        );
        assert_eq!(
            fallback,
            Some(QualityMode::Manual {
                height: 1080,
                fps: None
            })
        );
        // The fallback selection itself resolves to a playable 1080p60 stream.
        assert_eq!(
            pick_video_for_mode(&s, fallback.unwrap(), HwProfile::HwSupported)
                .unwrap()
                .unwrap()
                .itag,
            299
        );
        // An exact request needs no fallback.
        assert_eq!(
            manual_fallback_mode(
                &s,
                QualityMode::Manual {
                    height: 1080,
                    fps: Some(60)
                }
            ),
            None
        );
        // Unpinned height present at any fps is already exact.
        assert_eq!(
            manual_fallback_mode(
                &s,
                QualityMode::Manual {
                    height: 480,
                    fps: None
                }
            ),
            None
        );
    }

    #[test]
    fn manual_fallback_handles_missing_fps_variants_and_all_heights_above() {
        // Preferred fps missing at the preferred height: keep the height, drop
        // the fps pin (best fps at that height is used).
        let mut s = sample_streams();
        s.videos.retain(|v| v.height != 2160);
        s.videos
            .push(vfmt(313, "vp9", 2160, 30, 15_000_000, DynamicRange::Sdr));
        assert_eq!(
            manual_fallback_mode(
                &s,
                QualityMode::Manual {
                    height: 2160,
                    fps: Some(60)
                }
            ),
            Some(QualityMode::Manual {
                height: 2160,
                fps: None
            })
        );
        // Normalized 59fps request matches a 60fps variant exactly (WIN-FP1-006).
        assert_eq!(
            manual_fallback_mode(
                &sample_streams(),
                QualityMode::Manual {
                    height: 2160,
                    fps: Some(59)
                }
            ),
            None
        );

        // 1080p60 preferred but only 1080p30 exists.
        let mut s2 = sample_streams();
        s2.videos.retain(|v| v.height != 1080 || v.fps <= 30);
        assert_eq!(
            manual_fallback_mode(
                &s2,
                QualityMode::Manual {
                    height: 1080,
                    fps: Some(60)
                }
            ),
            Some(QualityMode::Manual {
                height: 1080,
                fps: None
            })
        );

        // Every available height exceeds the preference: pick the closest (lowest).
        let mut s3 = sample_streams();
        s3.videos.retain(|v| v.height > 480);
        assert_eq!(
            manual_fallback_mode(
                &s3,
                QualityMode::Manual {
                    height: 480,
                    fps: None
                }
            ),
            Some(QualityMode::Manual {
                height: 1080,
                fps: None
            })
        );

        // Non-manual modes and empty stream sets never fall back.
        assert_eq!(manual_fallback_mode(&s, QualityMode::Auto), None);
        let mut empty = sample_streams();
        empty.videos.clear();
        assert_eq!(
            manual_fallback_mode(
                &empty,
                QualityMode::Manual {
                    height: 2160,
                    fps: None
                }
            ),
            None
        );
    }

    // ---- FP4.7: aspect-ratio-independent quality classification ----------------
    //
    // User-verified reference ladder:
    //   2:1      1080p = 1920x960   2160p = 3840x1920
    //   4:3      2160p = 2880x2160
    //   ultrawide 2160p = 3840x1608
    //   16:9 must not regress.

    /// GjrDpMnb-x4 (2:1): 1080p = 1920x960, 2160p = 3840x1920. Raw-height
    /// classification showed "960p"/"1920p", reported 1080p unavailable and
    /// fell back to 960p; tiers must restore 1080p/2160p.
    #[test]
    fn fp47_two_to_one_video_advertises_tier_ladder() {
        let s = PlayerStreams {
            videos: vec![
                vfmt_as(
                    701,
                    "av01",
                    3840,
                    1920,
                    2160,
                    60,
                    22_000_000,
                    DynamicRange::Hdr10,
                ),
                vfmt_as(
                    313,
                    "vp9",
                    3840,
                    1920,
                    2160,
                    30,
                    15_000_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(
                    299,
                    "avc1",
                    1920,
                    960,
                    1080,
                    60,
                    4_500_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(
                    137,
                    "avc1",
                    1920,
                    960,
                    1080,
                    30,
                    2_800_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(135, "avc1", 854, 480, 480, 30, 900_000, DynamicRange::Sdr),
                vfmt_as(397, "av01", 854, 480, 480, 30, 500_000, DynamicRange::Sdr),
            ],
            ..sample_streams()
        };

        // The quality menu advertises the tier ladder, never 1920p/960p.
        let variants = available_quality_variants(&s);
        assert_eq!(
            variants,
            vec![(2160, vec![60, 30]), (1080, vec![60, 30]), (480, vec![30])]
        );

        // Manual 1080p resolves exactly (no more "1080p unavailable" fallback).
        assert_eq!(
            pick_video_for_mode(
                &s,
                QualityMode::Manual {
                    height: 1080,
                    fps: None
                },
                HwProfile::HwSupported
            )
            .unwrap()
            .unwrap()
            .itag,
            299
        );
        assert_eq!(
            manual_fallback_mode(
                &s,
                QualityMode::Manual {
                    height: 1080,
                    fps: None
                }
            ),
            None
        );
        // Manual 2160p60 on the 2:1 video selects the real 3840x1920 stream.
        assert_eq!(
            pick_video_for_mode(
                &s,
                QualityMode::Manual {
                    height: 2160,
                    fps: Some(60)
                },
                HwProfile::HwSupported
            )
            .unwrap()
            .unwrap()
            .width,
            3840
        );
        // Unavailable tier still falls back conservatively (FP4.2 semantics on tiers).
        assert_eq!(
            manual_fallback_mode(
                &s,
                QualityMode::Manual {
                    height: 1440,
                    fps: None
                }
            ),
            Some(QualityMode::Manual {
                height: 1080,
                fps: None
            })
        );
        // Best/Auto pick the 2160 tier despite height 1920.
        assert_eq!(
            pick_video_for_mode(&s, QualityMode::BestAvailable, HwProfile::HwSupported)
                .unwrap()
                .unwrap()
                .itag,
            701
        );
        assert_eq!(
            pick_video_for_mode(&s, QualityMode::Auto, HwProfile::SoftwareOnly)
                .unwrap()
                .unwrap()
                .itag,
            137
        );
    }

    /// OhHtIhUIBFo (4:3): 2160p = 2880x2160 — physical height already equals the
    /// tier; classification and 16:9-style selection must not regress.
    #[test]
    fn fp47_four_to_three_2160p_advertises_2160_tier() {
        let s = PlayerStreams {
            videos: vec![
                vfmt_as(
                    701,
                    "av01",
                    2880,
                    2160,
                    2160,
                    60,
                    22_000_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(
                    299,
                    "avc1",
                    1440,
                    1080,
                    1080,
                    60,
                    4_500_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(135, "avc1", 640, 480, 480, 30, 900_000, DynamicRange::Sdr),
            ],
            ..sample_streams()
        };
        assert_eq!(available_tiers(&s), vec![2160, 1080, 480]);
        assert_eq!(
            pick_video_for_mode(
                &s,
                QualityMode::Manual {
                    height: 2160,
                    fps: None
                },
                HwProfile::HwSupported
            )
            .unwrap()
            .unwrap()
            .itag,
            701
        );
    }

    /// GKWTG1YhOiA (ultrawide): 2160p = 3840x1608 — height 1608 is NOT the tier.
    #[test]
    fn fp47_ultrawide_2160p_advertises_2160_tier() {
        let s = PlayerStreams {
            videos: vec![
                vfmt_as(
                    701,
                    "av01",
                    3840,
                    1608,
                    2160,
                    60,
                    22_000_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(
                    299,
                    "avc1",
                    2560,
                    1072,
                    1440,
                    60,
                    6_500_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(
                    137,
                    "avc1",
                    1712,
                    720,
                    960,
                    30,
                    3_000_000,
                    DynamicRange::Sdr,
                ),
            ],
            ..sample_streams()
        };
        assert_eq!(available_tiers(&s), vec![2160, 1440, 960]);
        // Manual 2160p resolves to the physical 3840x1608 stream.
        let picked = pick_video_for_mode(
            &s,
            QualityMode::Manual {
                height: 2160,
                fps: Some(60),
            },
            HwProfile::HwSupported,
        )
        .unwrap()
        .unwrap();
        assert_eq!((picked.width, picked.height), (3840, 1608));
        // BatterySaver's <=1080 tier cap keeps the 960-tier stream, not 1080.
        assert_eq!(
            pick_video_for_mode(&s, QualityMode::BatterySaver, HwProfile::HwSupported)
                .unwrap()
                .unwrap()
                .itag,
            137
        );
    }

    /// Standard 16:9, square and portrait ladders: tier equals the smaller
    /// dimension; portrait 1080p is 1080x1920 (YouTube labels vertical by width).
    #[test]
    fn fp47_square_portrait_and_16x9_ladders_classify_by_tier() {
        let square = PlayerStreams {
            videos: vec![
                vfmt_as(
                    299,
                    "avc1",
                    1080,
                    1080,
                    1080,
                    60,
                    4_000_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(135, "avc1", 480, 480, 480, 30, 800_000, DynamicRange::Sdr),
            ],
            ..sample_streams()
        };
        assert_eq!(available_tiers(&square), vec![1080, 480]);
        assert_eq!(
            pick_video_for_mode(
                &square,
                QualityMode::Manual {
                    height: 1080,
                    fps: None
                },
                HwProfile::HwSupported
            )
            .unwrap()
            .unwrap()
            .itag,
            299
        );

        let portrait = PlayerStreams {
            videos: vec![
                vfmt_as(
                    299,
                    "avc1",
                    1080,
                    1920,
                    1080,
                    60,
                    4_500_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(135, "avc1", 480, 854, 480, 30, 900_000, DynamicRange::Sdr),
            ],
            ..sample_streams()
        };
        assert_eq!(available_tiers(&portrait), vec![1080, 480]);
        assert_eq!(
            pick_video_for_mode(
                &portrait,
                QualityMode::Manual {
                    height: 1080,
                    fps: Some(60)
                },
                HwProfile::HwSupported
            )
            .unwrap()
            .unwrap()
            .itag,
            299
        );

        // 16:9 regression guard: unchanged classification.
        assert_eq!(
            available_quality_variants(&sample_streams())[0],
            (2160, vec![60, 30])
        );
    }

    /// 30/60 fps at the same tier stay distinct variants; HDR ranking keys off
    /// dynamic range and bit depth exactly as before, on tiers.
    #[test]
    fn fp47_fps_and_hdr_variants_key_on_tier() {
        let mut s = sample_streams();
        s.videos
            .retain(|v| v.quality_tier == 2160 || v.quality_tier == 480);
        let variants = available_quality_variants(&s);
        assert_eq!(variants[0], (2160, vec![60, 30]));
        assert_eq!(variants.last(), Some(&(480, vec![30])));
        // Manual 2160p30 on a ladder that also has 2160p60 HDR picks the 30fps one.
        assert_eq!(
            pick_video_for_mode(
                &s,
                QualityMode::Manual {
                    height: 2160,
                    fps: Some(30)
                },
                HwProfile::HwSupported
            )
            .unwrap()
            .unwrap()
            .itag,
            313
        );
    }

    /// Malformed, missing and dimension-inconsistent labels must never fabricate
    /// a tier: the conservative dimension classification answers instead.
    #[test]
    fn fp47_missing_and_malformed_labels_fall_back_conservatively() {
        use crate::api::advertised_quality_tier;

        // Well-formed labels win (all user-verified reference shapes).
        assert_eq!(advertised_quality_tier(Some("2160p"), 3840, 1920), 2160);
        assert_eq!(advertised_quality_tier(Some("1080p"), 1920, 960), 1080);
        assert_eq!(advertised_quality_tier(Some("2160p"), 2880, 2160), 2160);
        assert_eq!(advertised_quality_tier(Some("2160p"), 3840, 1608), 2160);
        assert_eq!(
            advertised_quality_tier(Some("1080p60 HDR"), 1920, 1080),
            1080
        );
        assert_eq!(advertised_quality_tier(Some("2160"), 3840, 2160), 2160);

        // Malformed labels -> dimension fallback.
        assert_eq!(advertised_quality_tier(Some("tiny"), 1920, 1080), 1080);
        assert_eq!(advertised_quality_tier(Some("hd1080"), 1920, 1080), 1080);
        assert_eq!(advertised_quality_tier(Some("1920x1080"), 1920, 1080), 1080);
        assert_eq!(advertised_quality_tier(Some("30fps"), 1920, 1080), 1080);
        assert_eq!(advertised_quality_tier(Some(""), 1920, 1080), 1080);
        assert_eq!(advertised_quality_tier(None, 1920, 1080), 1080);

        // Dimension fallback: user-verified ladder.
        assert_eq!(advertised_quality_tier(None, 1920, 960), 1080);
        assert_eq!(advertised_quality_tier(None, 3840, 1920), 2160);
        assert_eq!(advertised_quality_tier(None, 2880, 2160), 2160);
        assert_eq!(advertised_quality_tier(None, 3840, 1608), 2160);
        assert_eq!(advertised_quality_tier(None, 1080, 1080), 1080);
        assert_eq!(advertised_quality_tier(None, 1080, 1920), 1080);
        assert_eq!(advertised_quality_tier(None, 640, 360), 360);
        assert_eq!(advertised_quality_tier(None, 256, 144), 144);

        // A corrupt label far outside the physical dimensions is rejected
        // (4320p on a 640x360 stream); unknown stays 0, never invented.
        assert_eq!(advertised_quality_tier(Some("4320p"), 640, 360), 360);
        assert_eq!(advertised_quality_tier(Some("144p"), 640, 360), 360);
        assert_eq!(advertised_quality_tier(None, 0, 0), 0);
        assert_eq!(advertised_quality_tier(Some("2160p"), 0, 0), 2160);
    }

    /// Adaptive (ABR) decisions must compare tiers so the 2:1 ladder switches
    /// between advertised 2160p/1080p, not physical 1920/960.
    #[test]
    fn fp47_adaptive_selection_compares_tiers() {
        use crate::streams::abr::{AbrController, AbrInputs};

        let s = PlayerStreams {
            videos: vec![
                vfmt_as(
                    701,
                    "av01",
                    3840,
                    1920,
                    2160,
                    60,
                    18_000_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(
                    299,
                    "avc1",
                    1920,
                    960,
                    1080,
                    60,
                    4_500_000,
                    DynamicRange::Sdr,
                ),
                vfmt_as(135, "avc1", 854, 480, 480, 30, 900_000, DynamicRange::Sdr),
            ],
            ..sample_streams()
        };
        let t0 = std::time::Instant::now();
        let mut abr = AbrController::new();
        let low = AbrInputs {
            mode: QualityMode::Auto,
            is_live: false,
            paused: false,
            recovery_hold: false,
            hw: HwProfile::HwSupported,
            current_height: 2160,
            current_media_bps: 18_128_000,
            audio_bps: 128_000,
            est_bps: 6_000_000.0,
            speed: 1.0,
            cache_secs: 2.5,
            rebuffer_count: 0,
            decoder_drops: 0,
            drop_frames: 0,
            hwdec_fallbacks: 0,
            downloaded_bytes: 1_000_000,
        };
        assert_eq!(abr.evaluate(&s, &low, t0), None);
        // Sustained low throughput downgrades the 2160 tier -> 1080 tier
        // (0.78*6M = 4.68M; the 1080-tier stream at ~4.6M fits).
        assert_eq!(
            abr.evaluate(&s, &low, t0 + std::time::Duration::from_secs(3)),
            Some(crate::streams::abr::AbrDecision::Switch {
                target_height: 1080,
                is_upgrade: false,
                reason: "low network throughput",
            })
        );
    }
}
