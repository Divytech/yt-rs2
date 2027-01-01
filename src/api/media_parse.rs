use serde_json::Value;

use super::browse_parse::text_of;
use super::models::{
    CaptionCue, CaptionTrack, CaptionTranslationLang, DynamicRange, MediaFormat, PlayerStreams,
    SkipSegment,
};

// Mirrors the visionOS InnerTube profile: returns direct adaptive stream URLs and
// HLS manifests without needing JS signature deciphering.
pub const VISIONOS_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

fn is_safe_media_url(raw: &str) -> bool {
    if raw.is_empty()
        || raw.len() > 8192
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(raw) else {
        return false;
    };
    let scheme_ok = parsed.scheme() == "https" || (cfg!(test) && parsed.scheme() == "http");
    scheme_ok
        && parsed.host_str().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

pub(crate) fn normalize_fps(fps: u64) -> u64 {
    match fps {
        23 => 24,
        29 => 30,
        47 => 48,
        58 | 59 => 60,
        119 => 120,
        n => n,
    }
}

fn parse_fps(val: &Value) -> u64 {
    let raw = val
        .as_u64()
        .map(|n| n as f64)
        .or_else(|| val.as_f64())
        .or_else(|| val.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        .filter(|f| f.is_finite() && *f > 0.0)
        .unwrap_or(0.0);
    normalize_fps(raw.round() as u64)
}

/// FP4.7: minimum/maximum plausible advertised tiers (YouTube's ladder runs
/// 144p..4320p). Labels outside this range are treated as malformed.
pub(crate) const MIN_QUALITY_TIER: u64 = 144;
pub(crate) const MAX_QUALITY_TIER: u64 = 4320;

/// FP4.7: parses the advertised tier out of an upstream quality label such as
/// `"2160p"`, `"1080p60"` or `"720p60 HDR"` (InnerTube `qualityLabel`, yt-dlp
/// `format_note`). Malformed labels (`"tiny"`, `"hd1080"`, `"Best"`, …) return
/// `None` so the conservative dimension fallback classifies instead.
fn parse_quality_label_tier(label: &str) -> Option<u64> {
    let label = label.trim();
    let digits_start = label.find(|c: char| c.is_ascii_digit())?;
    let rest = &label[digits_start..];
    let digits_end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (digits, tail) = rest.split_at(digits_end);
    let tier = digits.parse::<u64>().ok()?;
    // The digit run must be the tier: either the whole remaining label
    // (`"2160p"` stripped to `2160`) or immediately followed by the `p`
    // marker, after which fps/HDR suffixes are free-form (`"1080p60 HDR"`).
    // This rejects dimension-looking labels (`"1920x1080"`, `"h264 1080p"`)
    // and fps-only notes (`"30fps"`).
    let marker_ok = tail.is_empty() || tail.starts_with(['p', 'P']);
    if !marker_ok {
        return None;
    }
    (MIN_QUALITY_TIER..=MAX_QUALITY_TIER)
        .contains(&tier)
        .then_some(tier)
}

/// FP4.7: conservative aspect-aware classification from physical dimensions when
/// no reliable upstream label exists. YouTube advertises the tier as the 16:9
/// equivalent height: for wider-than-16:9 frames the tier follows the width
/// (user-verified: 2:1 1080p = 1920x960, 2:1 2160p = 3840x1920, ultrawide 2160p
/// = 3840x1608); for 16:9, 4:3, square and portrait frames the tier is the
/// smaller dimension (4:3 2160p = 2880x2160, square/portrait 1080p =
/// 1080x1080/1080x1920). Returns `0` when dimensions are unknown.
pub(crate) fn dimension_fallback_tier(width: u64, height: u64) -> u64 {
    if width == 0 || height == 0 {
        return 0;
    }
    if width * 9 > height * 16 {
        // Wider than 16:9: the advertised tier is this width's 16:9-equivalent
        // height (1920 -> 1080, 3840 -> 2160).
        (width * 9 + 8) / 16
    } else {
        width.min(height)
    }
}

/// FP4.7: the advertised quality tier for one stream. Prefers a well-formed
/// upstream label (`qualityLabel` / `format_note`) when it is consistent with
/// the physical dimensions (sanity band: the tier cannot be far below the
/// smaller dimension nor far above the larger one, e.g. a `4320p` label on a
/// 640x360 stream is corrupt); otherwise falls back to the conservative
/// dimension classification. Never invents a tier: unknown stays `0`.
pub(crate) fn advertised_quality_tier(label: Option<&str>, width: u64, height: u64) -> u64 {
    if let Some(tier) = label.and_then(parse_quality_label_tier) {
        if width == 0 || height == 0 {
            return tier;
        }
        let band_lo = width.min(height).saturating_sub(16);
        let band_hi = width.max(height).saturating_add(16);
        if (band_lo..=band_hi).contains(&tier) {
            return tier;
        }
    }
    dimension_fallback_tier(width, height)
}

fn short_codec(mime: &str) -> String {
    let codecs = mime
        .split("codecs=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap_or(mime);
    codecs.split('.').next().unwrap_or(codecs).to_owned()
}

fn full_codec_tag(mime: &str) -> &str {
    mime.split("codecs=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap_or(mime)
}

fn parse_dynamic_range(f: &Value) -> DynamicRange {
    let tc = f["colorInfo"]["transferCharacteristics"]
        .as_str()
        .or_else(|| f["dynamic_range"].as_str())
        .unwrap_or_default()
        .to_ascii_uppercase();
    if tc.contains("2084") || tc.contains("HDR10") || tc == "PQ" {
        DynamicRange::Hdr10
    } else if tc.contains("B67") || tc.contains("HLG") {
        DynamicRange::Hlg
    } else {
        DynamicRange::Sdr
    }
}

fn infer_bit_depth(codec_tag: &str, dr: DynamicRange) -> u8 {
    if dr.is_hdr()
        || codec_tag.contains(".10.")
        || codec_tag.ends_with(".10")
        || codec_tag.starts_with("vp09.02")
        || codec_tag.starts_with("vp9.2")
    {
        10
    } else {
        8
    }
}

fn codec_rank(codec: &str) -> u8 {
    match codec {
        "av01" => 3,
        "vp9" => 2,
        "avc1" => 1,
        _ => 0,
    }
}

pub fn parse_captions(resp: &Value) -> Vec<CaptionTrack> {
    resp["captions"]["playerCaptionsTracklistRenderer"]["captionTracks"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let base_url = t["baseUrl"].as_str()?.trim();
                    let lang = t["languageCode"].as_str().unwrap_or("und").to_owned();
                    let is_auto = t["kind"].as_str() == Some("asr");
                    let mut label = text_of(&t["name"]);
                    if label.is_empty() {
                        label = lang.clone();
                    }
                    is_safe_media_url(base_url).then(|| CaptionTrack {
                        lang,
                        label,
                        base_url: base_url.to_owned(),
                        is_auto,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_translation_languages(resp: &Value) -> Vec<CaptionTranslationLang> {
    resp["captions"]["playerCaptionsTracklistRenderer"]["translationLanguages"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let code = t["languageCode"].as_str()?.trim();
                    let name = text_of(&t["languageName"]);
                    (!code.is_empty() && !name.is_empty()).then(|| CaptionTranslationLang {
                        code: code.to_owned(),
                        name,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_json3_cues(resp: &Value) -> Vec<CaptionCue> {
    let mut cues = Vec::new();
    let Some(events) = resp["events"].as_array() else {
        return cues;
    };
    for ev in events {
        let Some(start_ms) = ev["tStartMs"].as_u64() else {
            continue;
        };
        let dur_ms = ev["dDurationMs"].as_u64().unwrap_or(2000).max(500);
        let raw = ev["segs"]
            .as_array()
            .map(|segs| {
                segs.iter()
                    .filter_map(|s| s["utf8"].as_str())
                    .collect::<String>()
            })
            .unwrap_or_default();
        let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            cues.push(CaptionCue {
                start_ms,
                end_ms: start_ms.saturating_add(dur_ms),
                text,
            });
        }
    }
    cues.sort_by_key(|c| c.start_ms);
    cues
}

pub fn active_caption(cues: &[CaptionCue], pos_ms: u64) -> Option<String> {
    if cues.is_empty() {
        return None;
    }
    let idx = cues.partition_point(|c| c.start_ms <= pos_ms);
    let scan_from = if cues.len() <= 32 {
        0
    } else {
        idx.saturating_sub(16)
    };
    let mut slots = [""; 2];
    let mut count = 0usize;
    for c in &cues[scan_from..idx] {
        if pos_ms < c.end_ms {
            if count < 2 {
                slots[count] = c.text.as_str();
                count += 1;
            } else {
                slots[0] = slots[1];
                slots[1] = c.text.as_str();
            }
        }
    }
    match count {
        0 => None,
        1 => Some(slots[0].to_owned()),
        _ => {
            let mut out = String::with_capacity(slots[0].len() + slots[1].len() + 1);
            out.push_str(slots[0]);
            out.push('\n');
            out.push_str(slots[1]);
            Some(out)
        }
    }
}

pub fn parse_sponsor_segments(resp: &Value) -> Vec<SkipSegment> {
    resp.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let seg = item["segment"].as_array()?;
                    let start = seg.first()?.as_f64()?;
                    let end = seg.get(1)?.as_f64()?;
                    (end > start + 0.5).then(|| SkipSegment {
                        category: item["category"].as_str().unwrap_or("sponsor").to_owned(),
                        start,
                        end,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_player(video_id: &str, resp: &Value) -> Result<PlayerStreams, String> {
    let status = resp["playabilityStatus"]["status"]
        .as_str()
        .unwrap_or("UNKNOWN");
    if status != "OK" {
        let reason = resp["playabilityStatus"]["reason"]
            .as_str()
            .unwrap_or("no reason given");
        return Err(format!("playabilityStatus {status}: {reason}"));
    }

    let formats = resp["streamingData"]["adaptiveFormats"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut videos = Vec::new();
    let mut audios: Vec<(u8, MediaFormat)> = Vec::new();

    for f in formats {
        let Some(url) = f["url"].as_str().filter(|u| is_safe_media_url(u)) else {
            continue;
        };
        let mime = f["mimeType"].as_str().unwrap_or_default();
        let Some(itag) = f["itag"].as_u64() else {
            continue;
        };
        let dr = parse_dynamic_range(f);
        let bit_depth = infer_bit_depth(full_codec_tag(mime), dr);
        let is_video = mime.starts_with("video/");
        let audio_track = &f["audioTrack"];
        let is_default_audio = audio_track["audioIsDefault"].as_bool().unwrap_or(true);
        let audio_lang = if !is_video {
            audio_track["id"]
                .as_str()
                .and_then(|id| id.split('.').next())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        } else {
            None
        };
        let audio_label = if !is_video {
            audio_track["displayName"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        } else {
            None
        };
        let width = f["width"].as_u64().unwrap_or(0);
        let height = f["height"].as_u64().unwrap_or(0);
        let item = MediaFormat {
            itag,
            is_video,
            codec: short_codec(mime),
            width,
            height,
            // FP4.7: prefer the upstream `qualityLabel` (`"1080p60"`, `"2160p"`);
            // conservative aspect-aware classification when absent/malformed.
            quality_tier: advertised_quality_tier(f["qualityLabel"].as_str(), width, height),
            fps: parse_fps(&f["fps"]),
            bitrate: f["bitrate"]
                .as_u64()
                .or_else(|| f["averageBitrate"].as_u64())
                .unwrap_or(0),
            content_length: f["contentLength"].as_str().and_then(|s| s.parse().ok()),
            dynamic_range: dr,
            bit_depth,
            audio_lang,
            audio_label,
            is_default_audio,
            url: url.to_owned(),
        };
        if item.is_video {
            videos.push(item);
        } else if mime.starts_with("audio/") {
            // Prefer non-DRC original/default track over AI dubs or DRC variants.
            let xtags = f["xtags"].as_str().unwrap_or_default();
            let is_dub = xtags.contains("dubbed") || !is_default_audio;
            let pref = if xtags.is_empty() && !is_dub {
                2
            } else if !is_dub {
                1
            } else {
                0
            };
            audios.push((pref, item));
        }
    }

    // FP4.7: order by advertised quality tier (physical height misclassifies
    // non-16:9 frames) — tier 0 (unknown) sorts last.
    videos.sort_by_key(|a| {
        std::cmp::Reverse((a.quality_tier, a.fps, codec_rank(&a.codec), a.bitrate))
    });
    audios.sort_by_key(|(pref, a)| {
        std::cmp::Reverse((*pref, u8::from(a.codec == "opus"), a.bitrate))
    });
    let audios: Vec<MediaFormat> = audios.into_iter().map(|(_, a)| a).collect();

    let hls_manifest_url = resp["streamingData"]["hlsManifestUrl"]
        .as_str()
        .filter(|u| is_safe_media_url(u))
        .map(str::to_owned);
    if videos.is_empty() && audios.is_empty() && hls_manifest_url.is_none() {
        return Err("no direct adaptive stream URLs or HLS manifest found".to_owned());
    }

    Ok(PlayerStreams {
        video_id: video_id.to_owned(),
        title: resp["videoDetails"]["title"]
            .as_str()
            .unwrap_or("(untitled)")
            .to_owned(),
        author: resp["videoDetails"]["author"]
            .as_str()
            .unwrap_or("(unknown)")
            .to_owned(),
        is_live: resp["videoDetails"]["isLive"]
            .as_bool()
            .or_else(|| resp["videoDetails"]["isLiveContent"].as_bool())
            .unwrap_or(false),
        // WIN-FP4-LIVE-001: no `isLiveContent` fallback here — the archive VOD of a finished
        // broadcast is a normal finite video and must complete on EOF like any VOD.
        is_active_live: resp["videoDetails"]["isLive"].as_bool().unwrap_or(false),
        // D4B.1: `isUpcoming` separates a scheduled broadcast (whose `isLiveContent`
        // is already `true`) from a completed/archived one.
        is_upcoming: resp["videoDetails"]["isUpcoming"]
            .as_bool()
            .unwrap_or(false),
        // D4B.1 (DVR pass): `isLiveDvrEnabled` marks an active broadcast whose
        // DVR window may be seeked within; absent means false (conservative).
        is_live_dvr_enabled: resp["videoDetails"]["isLiveDvrEnabled"]
            .as_bool()
            .unwrap_or(false),
        videos,
        audios,
        hls_manifest_url,
        captions: parse_captions(resp),
        translation_languages: parse_translation_languages(resp),
        playback_ua: VISIONOS_UA.to_owned(),
    })
}

pub fn parse_yt_dlp_json(
    video_id: &str,
    json: &Value,
    fallback_ua: &str,
) -> Result<PlayerStreams, String> {
    let mut videos = Vec::new();
    let mut audios = Vec::new();
    let mut hls_manifest_url = None;
    for f in json["formats"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let Some(url) = f["url"].as_str().filter(|u| is_safe_media_url(u)) else {
            continue;
        };
        if f["protocol"].as_str().is_some_and(|p| p.contains("m3u8")) {
            if hls_manifest_url.is_none() {
                hls_manifest_url = f["manifest_url"]
                    .as_str()
                    .filter(|u| is_safe_media_url(u))
                    .or(Some(url))
                    .map(str::to_owned);
            }
            continue;
        }
        let vcodec = f["vcodec"].as_str().unwrap_or("none");
        let acodec = f["acodec"].as_str().unwrap_or("none");
        let itag = f["format_id"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let size = f["filesize"]
            .as_u64()
            .or_else(|| f["filesize_approx"].as_u64());
        let bitrate = f["tbr"].as_f64().map_or(0, |k| (k * 1000.0) as u64);
        if vcodec != "none" && acodec == "none" {
            let short = vcodec.split('.').next().unwrap_or(vcodec).to_owned();
            let dr = parse_dynamic_range(f);
            let bit_depth = infer_bit_depth(vcodec, dr);
            let width = f["width"].as_u64().unwrap_or(0);
            let height = f["height"].as_u64().unwrap_or(0);
            videos.push(MediaFormat {
                itag,
                is_video: true,
                codec: short,
                width,
                height,
                // FP4.7: yt-dlp's `format_note` carries the advertised tier
                // (`"2160p"`, `"1080p60 HDR"`); fall back to the conservative
                // aspect-aware classification when absent/malformed.
                quality_tier: advertised_quality_tier(f["format_note"].as_str(), width, height),
                fps: parse_fps(&f["fps"]),
                bitrate,
                content_length: size,
                dynamic_range: dr,
                bit_depth,
                audio_lang: None,
                audio_label: None,
                is_default_audio: false,
                url: url.to_owned(),
            });
        } else if acodec != "none" && vcodec == "none" {
            let short = acodec.split('.').next().unwrap_or(acodec).to_owned();
            let lang = f["language"].as_str().map(str::to_owned);
            let label = f["format_note"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| lang.clone());
            audios.push(MediaFormat {
                itag,
                is_video: false,
                codec: short,
                width: 0,
                height: 0,
                quality_tier: 0,
                fps: 0,
                bitrate,
                content_length: size,
                dynamic_range: DynamicRange::Sdr,
                bit_depth: 0,
                audio_lang: lang,
                audio_label: label,
                is_default_audio: f["audio_track"].as_bool().unwrap_or(true),
                url: url.to_owned(),
            });
        }
    }
    // FP4.7: order by advertised quality tier (physical height misclassifies
    // non-16:9 frames) — tier 0 (unknown) sorts last.
    videos.sort_by_key(|a| {
        std::cmp::Reverse((a.quality_tier, a.fps, codec_rank(&a.codec), a.bitrate))
    });
    audios.sort_by_key(|a| std::cmp::Reverse((u8::from(a.codec == "opus"), a.bitrate)));
    if videos.is_empty() && audios.is_empty() && hls_manifest_url.is_none() {
        return Err("yt-dlp returned no playable streams".to_owned());
    }
    Ok(PlayerStreams {
        video_id: video_id.to_owned(),
        title: json["title"].as_str().unwrap_or("(untitled)").to_owned(),
        author: json["uploader"].as_str().unwrap_or("(unknown)").to_owned(),
        is_live: json["is_live"].as_bool().unwrap_or(false),
        is_active_live: json["is_live"].as_bool().unwrap_or(false),
        // D4B.1: yt-dlp reports scheduled broadcasts via `live_status: "is_upcoming"`
        // (and/or `is_upcoming`) — never classify those as completed media.
        is_upcoming: json["is_upcoming"].as_bool().unwrap_or(false)
            || json["live_status"].as_str() == Some("is_upcoming"),
        // D4B.1 (DVR pass): yt-dlp does not reliably expose the DVR flag;
        // accept the two known spellings if present, else conservative false.
        is_live_dvr_enabled: json["is_live_dvr_enabled"].as_bool().unwrap_or(false)
            || json["isLiveDvrEnabled"].as_bool().unwrap_or(false),
        videos,
        audios,
        hls_manifest_url,
        captions: Vec::new(),
        translation_languages: Vec::new(),
        playback_ua: fallback_ua.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::api::browse_parse::parse_cards;
    use crate::api::models::BroadcastKind;
    use crate::streams::resolver::{available_tiers, pick_audio, pick_video};

    #[test]
    fn parses_and_picks_player_video_audio_and_hls() {
        let fixture = json!({
            "playabilityStatus": {"status": "OK"},
            "videoDetails": {"title": "Test Video", "author": "Test Author"},
            "streamingData": {
                "hlsManifestUrl": "https://example.invalid/master.m3u8",
                "adaptiveFormats": [
                    {"itag": 137, "mimeType": "video/mp4; codecs=\"avc1.640028\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 3_500_000, "url": "https://example.invalid/137"},
                    {"itag": 399, "mimeType": "video/mp4; codecs=\"av01.0.08M.08\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 2_200_000, "url": "https://example.invalid/399"},
                    {"itag": 401, "mimeType": "video/mp4; codecs=\"av01.0.12M.08\"", "width": 3840, "height": 2160, "fps": 60, "bitrate": 12_000_000, "contentLength": "30630728", "url": "https://example.invalid/401"},
                    {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128_000, "url": "https://example.invalid/140"},
                    {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 140_000, "url": "https://example.invalid/251"}
                ]
            }
        });
        let parsed = parse_player("vid12345678", &fixture).unwrap();
        assert_eq!(available_tiers(&parsed), vec![2160, 1080]);
        assert_eq!(pick_video(&parsed, 2160).unwrap().itag, 401);
        assert_eq!(
            pick_video(&parsed, 2160).unwrap().content_length,
            Some(30_630_728)
        );
        assert_eq!(pick_video(&parsed, 1080).unwrap().itag, 399);
        assert_eq!(pick_audio(&parsed).unwrap().itag, 251);
        assert!(parsed.hls_manifest_url.is_some());
    }

    #[test]
    fn parse_player_distinguishes_active_live_from_past_live_archive() {
        // WIN-FP4-LIVE-001: only `videoDetails.isLive` marks an *active* broadcast.
        // `isLiveContent` stays true forever on the archive VOD of a finished stream
        // (legacy `is_live` fallback keeps that meaning) — a past-live VOD must complete
        // on EOF like any normal video, so `is_active_live` must NOT inherit the fallback.
        let base_formats = json!([
            {"itag": 137, "mimeType": "video/mp4; codecs=\"avc1.640028\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 3_500_000, "url": "https://example.invalid/137"},
            {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128_000, "url": "https://example.invalid/140"}
        ]);
        let active = parse_player(
            "vid12345678",
            &json!({
                "playabilityStatus": {"status": "OK"},
                "videoDetails": {"title": "Now", "author": "A", "isLive": true, "isLiveContent": true},
                "streamingData": {"adaptiveFormats": base_formats}
            }),
        )
        .unwrap();
        assert!(active.is_live);
        assert!(active.is_active_live);

        let archive = parse_player(
            "vid12345678",
            &json!({
                "playabilityStatus": {"status": "OK"},
                "videoDetails": {"title": "Was Live", "author": "A", "isLiveContent": true},
                "streamingData": {"adaptiveFormats": base_formats}
            }),
        )
        .unwrap();
        assert!(
            archive.is_live,
            "legacy is_live keeps the isLiveContent fallback"
        );
        assert!(
            !archive.is_active_live,
            "a finished broadcast is a finite VOD"
        );
    }

    #[test]
    fn d4b1_broadcast_kind_classifies_the_five_broadcast_states() {
        // D4B.1: the resolved broadcast classification distinguishes ordinary finite
        // media, a completed/archived broadcast, an active broadcast and an upcoming
        // one. Reproduction reference: an archived broadcast (isLiveContent=true,
        // isLive=false) must behave like finite media, not like an active livestream.
        let base_formats = json!([
            {"itag": 137, "mimeType": "video/mp4; codecs=\"avc1.640028\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 3_500_000, "url": "https://example.invalid/137"},
            {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128_000, "url": "https://example.invalid/140"}
        ]);
        let player = |details: Value| {
            parse_player(
                "vid12345678",
                &json!({
                    "playabilityStatus": {"status": "OK"},
                    "videoDetails": details,
                    "streamingData": {"adaptiveFormats": base_formats}
                }),
            )
            .unwrap()
        };

        // A1: ordinary finite video — no livestream metadata at all.
        let finite = player(json!({"title": "Ordinary", "author": "A"}));
        assert!(!finite.is_live && !finite.is_active_live && !finite.is_upcoming);
        assert_eq!(finite.broadcast_kind(), BroadcastKind::Finite);

        // A2: completed/archived broadcast — isLiveContent stays true forever on the
        // archive VOD of a finished stream; with finite media present it is finite.
        let archived = player(json!({"title": "Was Live", "author": "A", "isLiveContent": true}));
        assert!(archived.is_live, "legacy is_live keeps the fallback");
        assert!(!archived.is_active_live);
        assert!(!archived.is_upcoming);
        assert_eq!(archived.broadcast_kind(), BroadcastKind::ArchivedLive);

        // A3: a genuinely active broadcast stays classified live.
        let active =
            player(json!({"title": "Now", "author": "A", "isLive": true, "isLiveContent": true}));
        assert!(active.is_live && active.is_active_live);
        assert_eq!(active.broadcast_kind(), BroadcastKind::ActiveLive);

        // A4: an upcoming/scheduled broadcast (isUpcoming) must never be mistaken
        // for a completed broadcast even though isLiveContent is already true.
        let upcoming = player(
            json!({"title": "Soon", "author": "A", "isLiveContent": true, "isUpcoming": true}),
        );
        assert!(upcoming.is_upcoming);
        assert_eq!(upcoming.broadcast_kind(), BroadcastKind::Upcoming);
    }

    #[test]
    fn d4b1_archived_broadcast_with_absent_is_live_classifies_finite_and_dvr_parses() {
        // D4B.1 (reported Windows shape for M7lc1UVf-VE): `isLive` is ABSENT
        // (None, not false), `isLiveContent=true`, finite length + adaptive
        // formats. The absent field must not mean "active livestream": the
        // legacy fallback yields ArchivedLive exactly like `isLive=false`.
        let base_formats = json!([
            {"itag": 137, "mimeType": "video/mp4; codecs=\"avc1.640028\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 3_500_000, "url": "https://example.invalid/137"},
            {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128_000, "url": "https://example.invalid/140"}
        ]);
        let player = |details: Value| {
            parse_player(
                "vid12345678",
                &json!({
                    "playabilityStatus": {"status": "OK"},
                    "videoDetails": details,
                    "streamingData": {"adaptiveFormats": base_formats}
                }),
            )
            .unwrap()
        };

        let archived = player(json!({
            "title": "Was Live", "author": "A", "lengthSeconds": "1344", "isLiveContent": true
        }));
        assert!(archived.is_live, "isLiveContent fallback still applies");
        assert!(
            !archived.is_active_live,
            "absent isLive must not mean active"
        );
        assert!(!archived.is_upcoming);
        assert!(!archived.is_live_dvr_enabled);
        assert_eq!(archived.broadcast_kind(), BroadcastKind::ArchivedLive);

        // Active DVR broadcast: DVR flag parses, kind stays ActiveLive.
        let dvr = player(json!({
            "title": "Now", "author": "A", "isLive": true, "isLiveContent": true,
            "isLiveDvrEnabled": true
        }));
        assert!(dvr.is_active_live && dvr.is_live_dvr_enabled);
        assert_eq!(dvr.broadcast_kind(), BroadcastKind::ActiveLive);

        // Active broadcast without the DVR field: conservative false.
        let plain = player(json!({
            "title": "Now", "author": "A", "isLive": true, "isLiveContent": true
        }));
        assert!(plain.is_active_live && !plain.is_live_dvr_enabled);

        // A stale DVR flag on a finished broadcast changes nothing.
        let archived_dvr_flag = player(json!({
            "title": "Was Live", "author": "A", "isLiveContent": true,
            "isLiveDvrEnabled": true
        }));
        assert_eq!(
            archived_dvr_flag.broadcast_kind(),
            BroadcastKind::ArchivedLive
        );
    }

    #[test]
    fn d4b1_contradictory_live_metadata_is_classified_conservatively() {
        // A5: historical livestream metadata without any finite media cannot
        // confirm a completed broadcast — the classification stays conservative
        // and download eligibility keeps refusing it through the formats gate.
        let hls_only = parse_player(
            "vid12345678",
            &json!({
                "playabilityStatus": {"status": "OK"},
                "videoDetails": {"title": "Odd", "author": "A", "isLiveContent": true},
                "streamingData": {
                    "hlsManifestUrl": "https://example.invalid/live/master.m3u8"
                }
            }),
        )
        .unwrap();
        assert!(hls_only.is_live, "legacy fallback preserved");
        assert!(!hls_only.is_active_live);
        assert_eq!(hls_only.broadcast_kind(), BroadcastKind::Ambiguous);
    }

    #[test]
    fn d4b1_stream_refresh_preserves_broadcast_classification_across_lifecycle() {
        // A10: a stream refresh/recovery resolve is an ordinary `parse_player` of
        // the same video — the classification follows the broadcast's lifecycle
        // consistently (upcoming before start, active during, archived after it
        // ends) instead of being latched from stale metadata.
        let base_formats = json!([
            {"itag": 137, "mimeType": "video/mp4; codecs=\"avc1.640028\"", "width": 1920, "height": 1080, "fps": 60, "bitrate": 3_500_000, "url": "https://example.invalid/137"}
        ]);
        let resolve = |details: Value| {
            parse_player(
                "vid12345678",
                &json!({
                    "playabilityStatus": {"status": "OK"},
                    "videoDetails": details,
                    "streamingData": {"adaptiveFormats": base_formats}
                }),
            )
            .unwrap()
        };
        let before = resolve(
            json!({"title": "Scheduled", "author": "A", "isLiveContent": true, "isUpcoming": true}),
        );
        assert_eq!(before.broadcast_kind(), BroadcastKind::Upcoming);
        let during = resolve(
            json!({"title": "On Air", "author": "A", "isLive": true, "isLiveContent": true}),
        );
        assert_eq!(during.broadcast_kind(), BroadcastKind::ActiveLive);
        let after = resolve(json!({"title": "Replay", "author": "A", "isLiveContent": true}));
        assert_eq!(after.broadcast_kind(), BroadcastKind::ArchivedLive);
    }

    #[test]
    fn d4b1_yt_dlp_upcoming_status_is_not_completed_media() {
        // A4 (external resolver path): yt-dlp reports scheduled broadcasts via
        // `live_status: "is_upcoming"` — those must not classify as completed media.
        let upcoming = parse_yt_dlp_json(
            "vid12345678",
            &json!({
                "title": "Premiere Soon",
                "uploader": "C",
                "is_live": false,
                "live_status": "is_upcoming",
                "formats": [
                    {"format_id": "399", "vcodec": "av01.0", "acodec": "none", "width": 1920, "height": 1080, "fps": 30.0, "tbr": 1200.0, "filesize": 12345, "url": "https://example.invalid/v"}
                ]
            }),
            "Mozilla/5.0",
        )
        .unwrap();
        assert!(upcoming.is_upcoming);
        assert_eq!(upcoming.broadcast_kind(), BroadcastKind::Upcoming);

        // An archived broadcast resolved through the external resolver is finite
        // media as well (no active-live flag, no upcoming status).
        let archived = parse_yt_dlp_json(
            "vid12345678",
            &json!({
                "title": "Was Live Once",
                "uploader": "C",
                "is_live": false,
                "live_status": "post_live",
                "formats": [
                    {"format_id": "399", "vcodec": "av01.0", "acodec": "none", "width": 1920, "height": 1080, "fps": 30.0, "tbr": 1200.0, "filesize": 12345, "url": "https://example.invalid/v"}
                ]
            }),
            "Mozilla/5.0",
        )
        .unwrap();
        assert!(!archived.is_upcoming && !archived.is_active_live);
        assert_eq!(archived.broadcast_kind(), BroadcastKind::Finite);
    }

    #[test]
    fn rejects_unplayable_player_status() {
        let refused = json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "Sign in to confirm"}});
        let err = parse_player("vid12345678", &refused).unwrap_err();
        assert!(err.contains("LOGIN_REQUIRED"));

        let empty = json!({"playabilityStatus": {"status": "OK"}, "streamingData": {"adaptiveFormats": []}});
        assert!(parse_player("vid12345678", &empty).is_err());
    }

    #[test]
    fn parses_gaming_video_card_captions_sponsorblock_and_yt_dlp() {
        let gaming = json!({
            "videoCardRenderer": {
                "videoId": "rz1B4B2yBZY",
                "title": {"runs": [{"text": "GTA VI Trailer"}]},
                "bylineText": {"runs": [{"text": "Rockstar Games"}]},
                "metadataText": {"simpleText": "200M views"},
                "lengthText": {"simpleText": "1:31"}
            }
        });
        let cards = parse_cards(&gaming, 5);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].channel, "Rockstar Games");
        assert_eq!(cards[0].meta, "200M views");
        assert_eq!(cards[0].duration, "1:31");

        let player = json!({
            "playabilityStatus": {"status": "OK"},
            "streamingData": {"adaptiveFormats": [{"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://ex/a"}]},
            "captions": {"playerCaptionsTracklistRenderer": {"captionTracks": [
                {"languageCode": "en", "name": {"simpleText": "English"}, "baseUrl": "https://ex/cap?v=1"}
            ]}}
        });
        let parsed = parse_player("vid12345678", &player).unwrap();
        assert_eq!(parsed.captions.len(), 1);
        assert_eq!(parsed.captions[0].label, "English");

        let json3 = json!({"events": [
            {"tStartMs": 1000, "dDurationMs": 2500, "segs": [{"utf8": "Hello "}, {"utf8": "Rust"}]},
            {"tStartMs": 4000, "dDurationMs": 1500, "segs": [{"utf8": "world"}]}
        ]});
        let cues = parse_json3_cues(&json3);
        assert_eq!(cues.len(), 2);
        assert_eq!(active_caption(&cues, 2000).as_deref(), Some("Hello Rust"));
        assert_eq!(active_caption(&cues, 3600), None);

        // Large caption timeline (>32 cues) uses binary search & keeps up to 2 overlapping lines.
        let mut many_events = Vec::new();
        for i in 0..50u64 {
            many_events.push(json!({"tStartMs": i * 2000, "dDurationMs": 1500, "segs": [{"utf8": format!("cue-{i}")}]}));
        }
        many_events
            .push(json!({"tStartMs": 80000, "dDurationMs": 3000, "segs": [{"utf8": "overlap-2"}]}));
        let many_cues = parse_json3_cues(&json!({"events": many_events}));
        assert_eq!(
            active_caption(&many_cues, 80500).as_deref(),
            Some("cue-40\noverlap-2")
        );
        assert_eq!(
            active_caption(&many_cues, 81800).as_deref(),
            Some("overlap-2")
        );

        let sb = parse_sponsor_segments(&json!([{"category": "outro", "segment": [10.0, 20.5]}]));
        assert_eq!(sb.len(), 1);
        assert_eq!(sb[0].category, "outro");

        let ytdlp = parse_yt_dlp_json(
            "abc12345678",
            &json!({
                "title": "Fallback Title",
                "uploader": "Channel",
                "formats": [
                    {"format_id": "399", "vcodec": "av01.0", "acodec": "none", "width": 1920, "height": 1080, "fps": 30.0, "tbr": 1200.0, "filesize": 12345, "url": "https://ex/v"},
                    {"format_id": "251", "vcodec": "none", "acodec": "opus", "tbr": 140.0, "url": "https://ex/a"}
                ]
            }),
            "Mozilla/5.0",
        )
        .unwrap();
        assert_eq!(ytdlp.videos[0].itag, 399);
        assert_eq!(ytdlp.audios[0].itag, 251);

        let dubbed = json!({
            "playabilityStatus": {"status": "OK"},
            "streamingData": {"adaptiveFormats": [
                {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 160_000, "xtags": "acont=dubbed", "audioTrack": {"audioIsDefault": false}, "url": "https://ex/dub"},
                {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 140_000, "xtags": "drc=1", "url": "https://ex/drc"},
                {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 135_000, "url": "https://ex/orig"}
            ]}
        });
        let p_orig = parse_player("vid12345678", &dubbed).unwrap();
        assert_eq!(pick_audio(&p_orig).unwrap().url, "https://ex/orig");
    }

    #[test]
    fn rejects_unsafe_media_and_caption_urls() {
        let bad = json!({
            "playabilityStatus": {"status": "OK"},
            "streamingData": {
                "hlsManifestUrl": "file:///etc/passwd",
                "adaptiveFormats": [
                    {"itag": 137, "mimeType": "video/mp4; codecs=\"avc1\"", "url": "javascript:alert(1)"},
                    {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://user:pass@evil.example/a"},
                    {"itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "https://ex/bad\nline"}
                ]
            },
            "captions": {"playerCaptionsTracklistRenderer": {"captionTracks": [
                {"languageCode": "en", "name": {"simpleText": "Bad"}, "baseUrl": "https://user@youtube.com/api/timedtext"}
            ]}}
        });
        assert!(parse_player("vid12345678", &bad).is_err());
        assert!(parse_captions(&bad).is_empty());
    }

    #[test]
    fn parses_fractional_ntsc_fps_into_nominal_60fps() {
        let fixture = json!({
            "playabilityStatus": {"status": "OK"},
            "streamingData": {
                "adaptiveFormats": [
                    {"itag": 401, "mimeType": "video/mp4; codecs=\"av01.0.08M.08\"", "width": 3840, "height": 2160, "fps": 59.94, "bitrate": 14_000_000, "url": "https://ex/4k60f"},
                    {"itag": 315, "mimeType": "video/webm; codecs=\"vp9\"", "width": 3840, "height": 2160, "fps": 59, "bitrate": 15_000_000, "url": "https://ex/4k59"},
                    {"itag": 137, "mimeType": "video/mp4; codecs=\"avc1.640028\"", "width": 1920, "height": 1080, "fps": 29.97, "bitrate": 3_000_000, "url": "https://ex/1080p30f"},
                    {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 128_000, "url": "https://ex/a"}
                ]
            }
        });
        let parsed = parse_player("vid12345678", &fixture).unwrap();
        assert_eq!(parsed.videos.len(), 3);
        assert!(
            parsed
                .videos
                .iter()
                .take(2)
                .all(|v| v.height == 2160 && v.fps == 60)
        );
        assert_eq!(parsed.videos[2].fps, 30);
    }
}
