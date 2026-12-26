use std::collections::HashSet;

use eframe::egui::{self, Color32, RichText, Sense, Stroke, Ui, Vec2, vec2};

use crate::api::{
    AccountActionKind, CaptionCue, Comment, DeArrowInfo, DynamicRange, LiveChatMessage, RydVotes,
    SearchEntry, SkipSegment, VideoCard, WatchLoad, active_caption,
};
use crate::backend::BrowseTab;
use crate::mpv::state::PlaybackPhase;
use crate::mpv::{AudioDeviceEntry, PlaybackStatus, ToneMapping};
use crate::storage::{
    AutoplayPolicy, CollectionKind, CollectionSummary, RepeatMode, SearchHistoryItem,
    VideoLibraryFlags,
};
use crate::streams::net::{BufferProfile, NetTelemetry, PowerMode};
use crate::streams::quality::{AudioTrackChoice, QualityMode};
use crate::thumbs::ThumbCache;

use super::components::{
    CONTENT_FADE_SECS, CardViewCtx, SearchScrollState, chapters_bar_with_source,
    draw_card_action_menu, draw_search_link_menu, home_grid_scrolled, paint_caption_overlay_styled,
    paint_rich_text_interactive, related_list_scrolled, search_entries_scrolled, skeleton_home,
    skeleton_related, skeleton_search, video_grid_scrolled,
};
use super::controls::{RepliesView, comments_section, watch_overlay_controls};
use super::helpers::{UiAction, WatchControls, fit_aspect, fmt_time};

/// Per-frame viewport effects computed by the runner: a reusable cached
/// thumbnail URL for the loading placeholder (fixes the video-switch thumbnail
/// delay) and an optional shared-element morph from a clicked card or the
/// mini-player.
pub struct ViewportFx<'a> {
    /// Already-cached thumbnail URL preferred over a fresh `hqdefault.jpg`.
    pub placeholder_url: Option<&'a str>,
    /// Shared-element start rect (`None` once the morph settles).
    pub morph_from: Option<egui::Rect>,
    /// Smoothstep morph progress in `0.0..=1.0`.
    pub morph_t: f32,
    /// Starting corner radius for the active incoming morph.
    pub morph_start_radius: f32,
    /// When true, interpolate top corners only (matches video mini-player stage).
    pub morph_top_corners_only: bool,
    /// When true, center-crop thumbnail UV square (matches audio CD artwork).
    pub morph_square_crop: bool,
    /// When true, hide the destination stage media while the morph flies in.
    pub hide_media: bool,
    /// Controls/metadata opacity fade-in over the final 80 ms of the morph.
    pub controls_alpha: f32,
    /// Thumbnail -> decoded frame crossfade progress (`0.0..=1.0`, `1.0` when done).
    pub thumb_xfade_t: f32,
    /// When true, show the neutral loading surface instead of a video thumbnail
    /// if no retained frame texture is available (e.g. Audio-Only -> Video switch).
    pub suppress_thumb: bool,
    /// Retained frame dimensions used when libmpv has not yet reported video-params
    /// (e.g. right after switching back from Audio-Only mode).
    pub retained_size: Option<(i64, i64)>,
}

/// Center-cropped square UV rectangle so non-square thumbnails never stretch.
pub fn square_crop_uv(size: Vec2) -> egui::Rect {
    let (half_u, half_v) = if size.x >= size.y && size.x > 0.0 {
        (0.5 * (size.y / size.x), 0.5)
    } else if size.y > 0.0 {
        (0.5, 0.5 * (size.x / size.y))
    } else {
        (0.5, 0.5)
    };
    egui::Rect::from_min_max(
        egui::pos2(0.5 - half_u, 0.5 - half_v),
        egui::pos2(0.5 + half_u, 0.5 + half_v),
    )
}

fn lerp_point(a: egui::Pos2, b: egui::Pos2, t: f32) -> egui::Pos2 {
    egui::pos2(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

pub struct WatchPageProps<'a> {
    pub tex_id: Option<egui::TextureId>,
    pub fx: Option<ViewportFx<'a>>,
    pub active_video_id: Option<&'a str>,
    pub watch: Option<&'a WatchLoad>,
    pub loading_watch: bool,
    pub loading_related: bool,
    pub can_undo_sponsor: bool,
    pub library_flags: VideoLibraryFlags,
    pub playlists: &'a [CollectionSummary],
    pub watched_ids: &'a HashSet<String>,
    pub signed_in: bool,
    pub account_liked: Option<bool>,
    /// FP4.6C: verified Google-account subscription state for this video's channel
    /// (shared with Channel / Shorts; `None` = Unknown — never fabricated).
    pub account_subscribed: Option<bool>,
    pub offline_notice: Option<&'a str>,
    pub queue_pos: Option<usize>,
    pub queue_len: usize,
    pub comments: &'a [Comment],
    pub expanded_comments: &'a HashSet<String>,
    pub loading_comments: bool,
    pub replies: Option<RepliesView<'a>>,
    pub has_more_comments: bool,
    pub caption_cues: &'a [CaptionCue],
    pub caption_track: Option<usize>,
    pub caption_tlang: Option<&'a str>,
    pub sub_font_scale: f32,
    pub sub_bottom_margin: f32,
    pub sub_bg_alpha: u8,
    pub sponsor_skip: bool,
    pub sponsor_segments: &'a [SkipSegment],
    pub sb_categories: &'a str,
    pub sb_channel_excluded: bool,
    pub sponsor_note: Option<&'a str>,
    pub ryd_enabled: bool,
    pub ryd_votes: Option<&'a RydVotes>,
    pub dearrow_enabled: bool,
    pub dearrow_info: Option<&'a DeArrowInfo>,
    pub dearrow_show_original: bool,
    pub live_chat_open: bool,
    pub live_chat_messages: &'a [LiveChatMessage],
    pub has_live_chat: bool,
    pub quality: QualityMode,
    pub audio_lang: Option<&'a str>,
    pub status: &'a PlaybackStatus,
    pub render_fps: f32,
    pub ui_fps: f32,
    pub cpu_gl_ms: f32,
    pub gpu_gl_ms: Option<f32>,
    pub stream_summary: &'a str,
    pub video_bitrate: u64,
    pub audio_bitrate: u64,
    pub dynamic_range: DynamicRange,
    pub bit_depth: u8,
    pub volume: f64,
    pub speed: f64,
    pub loudnorm: bool,
    pub autoplay_policy: AutoplayPolicy,
    pub repeat_mode: RepeatMode,
    pub tone_mapping: ToneMapping,
    pub safe_mode: bool,
    pub interpolation: bool,
    pub audio_devices: &'a [AudioDeviceEntry],
    pub selected_audio_device: &'a str,
    pub show_stats: bool,
    pub buffer_profile: BufferProfile,
    pub power_mode: PowerMode,
    pub video_variants: &'a [(u64, Vec<u64>)],
    pub audio_tracks: &'a [AudioTrackChoice],
    pub net: &'a NetTelemetry,
    pub abr_note: Option<&'a str>,
    pub recovery_attempts: u32,
    pub status_note: Option<&'a str>,
    pub pip_open: bool,
    pub audio_only: bool,
    pub always_on_top: bool,
    pub scroll_wheel_volume: bool,
}

/// Ordered HTTPS candidates for normal Watch loading posters, preferring clean
/// `16:9` high-res art (`maxresdefault` / `hq720`) over `4:3` `hqdefault.jpg`.
pub(crate) fn watch_thumb_candidates(id: &str, card_url: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |u: String| {
        if !u.is_empty() && !out.contains(&u) {
            out.push(u);
        }
    };
    let low_res = card_url.is_empty()
        || card_url.contains("/hqdefault.")
        || card_url.contains("/mqdefault.")
        || card_url.contains("/default.")
        || card_url.contains("/sddefault.");
    if !low_res {
        push(card_url.to_owned());
    }
    if crate::api::is_video_id(id) {
        push(format!("https://i.ytimg.com/vi/{id}/maxresdefault.jpg"));
        push(format!("https://i.ytimg.com/vi/{id}/hq720.jpg"));
        push(format!("https://i.ytimg.com/vi/{id}/sddefault.jpg"));
        push(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"));
        if !card_url.is_empty() {
            push(card_url.to_owned());
        }
        push(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));
    } else if !card_url.is_empty() {
        push(card_url.to_owned());
    }
    out
}

/// Paint a Watch thumbnail placeholder using cover-crop UVs so `4:3` `hqdefault.jpg`
/// fallbacks never stretch or reveal baked-in horizontal black bars inside a `16:9` stage.
fn paint_video_placeholder(
    ui: &mut Ui,
    rect: egui::Rect,
    vid: &str,
    placeholder_url: Option<&str>,
    rounding: f32,
    cache: &mut ThumbCache,
) {
    let card_url = placeholder_url.filter(|u| !u.is_empty()).unwrap_or("");
    let candidates = watch_thumb_candidates(vid, card_url);
    let tex = cache.texture_hq(ui, &candidates).or_else(|| {
        (!card_url.is_empty())
            .then(|| cache.texture(ui, rect, card_url))
            .flatten()
    });
    if let Some((tid, tex_size)) = tex {
        egui::Image::new(egui::load::SizedTexture::new(tid, rect.size()))
            .uv(super::shorts::cover_uv(tex_size, rect.size()))
            .corner_radius(rounding)
            .paint_at(ui, rect);
    } else {
        ui.painter()
            .rect_filled(rect, rounding, ui.visuals().faint_bg_color);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn video_viewport(
    ui: &mut Ui,
    tex_id: Option<egui::TextureId>,
    stage_size: Vec2,
    video_w: i64,
    video_h: i64,
    caption_cues: &[CaptionCue],
    time_pos: f64,
    sub_scale: f32,
    sub_margin: f32,
    sub_alpha: u8,
    video_size_px: &mut [i32; 2],
    volume: f64,
    scroll_wheel_volume: bool,
    paused: bool,
    muted: bool,
    pip_open: bool,
    audio_only: bool,
    always_on_top: bool,
    phase: PlaybackPhase,
    video_id: Option<&str>,
    fx: Option<&ViewportFx<'_>>,
    mut thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let (draw_w, draw_h) = if tex_id.is_some()
        && (video_w <= 0 || video_h <= 0)
        && let Some((rw, rh)) = fx.and_then(|f| f.retained_size)
    {
        (rw, rh)
    } else {
        (video_w, video_h)
    };
    let draw_size = fit_aspect(stage_size, draw_w, draw_h);
    let ppp = ui.ctx().pixels_per_point();
    let target_px = [
        (draw_size.x * ppp).round() as i32,
        (draw_size.y * ppp).round() as i32,
    ];
    if target_px[0] > 0 && target_px[1] > 0 && !pip_open && !audio_only {
        *video_size_px = target_px;
    }
    if phase == PlaybackPhase::Error {
        let (stage, _) = ui.allocate_exact_size(stage_size, Sense::hover());
        ui.painter()
            .rect_filled(stage, 0.0, ui.visuals().window_fill);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(stage)
                .layout(egui::Layout::top_down(egui::Align::Center)),
            |ui| {
                ui.add_space((stage.height() * 0.5 - 38.0).max(0.0));
                ui.heading("Video unavailable");
                if ui.button("Retry playback").clicked() {
                    acts.push(UiAction::RetryWatch);
                }
            },
        );
        return;
    }
    let (stage_rect, resp) = ui.allocate_exact_size(stage_size, Sense::click());
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::unique("last-watch-stage-rect"), stage_rect));
    let rect = egui::Rect::from_center_size(stage_rect.center(), draw_size);
    ui.painter().rect_filled(stage_rect, 0.0, Color32::BLACK);
    let hide_media = fx.is_some_and(|f| f.hide_media);
    let suppress_thumb = fx.is_some_and(|f| f.suppress_thumb);
    let thumb_xfade_t = fx.map_or(1.0, |f| f.thumb_xfade_t);
    if hide_media {
        // Leave only the clean backdrop underneath so a single media surface flies in.
    } else if audio_only {
        ui.painter().text(
            stage_rect.center(),
            egui::Align2::CENTER_CENTER,
            "Audio-Only Mode — Video stream disabled",
            egui::FontId::proportional(15.0),
            Color32::from_gray(200),
        );
    } else if pip_open {
        ui.painter().text(
            stage_rect.center(),
            egui::Align2::CENTER_CENTER,
            "Playing in Picture-in-Picture window (click to return)",
            egui::FontId::proportional(15.0),
            Color32::from_gray(200),
        );
    } else if let Some(id) = tex_id {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        // When a newly opened video transitions from its cached thumbnail to its
        // first decoded frame, crossfade cleanly over `MORPH_THUMB_XFADE_SECS` (100 ms).
        if thumb_xfade_t < 1.0
            && !suppress_thumb
            && let Some(cache) = thumbs.as_mut()
            && let Some(vid) = video_id.filter(|v| crate::api::is_video_id(v))
        {
            paint_video_placeholder(
                ui,
                rect,
                vid,
                fx.and_then(|f| f.placeholder_url),
                0.0,
                cache,
            );
            ui.painter()
                .image(id, rect, uv, Color32::WHITE.gamma_multiply(thumb_xfade_t));
        } else {
            ui.painter().image(id, rect, uv, Color32::WHITE);
        }
    } else if let Some(vid) = video_id.filter(|v| crate::api::is_video_id(v)) {
        // Prefer clean 16:9 high-res art with cover-crop framing (falling back
        // immediately to the already-cached card thumbnail on frame 0 so baked-in
        // 4:3 `hqdefault.jpg` black bars never appear). During mode switches/reloads
        // with no retained frame, show the neutral loading surface.
        if !suppress_thumb && let Some(cache) = thumbs.as_mut() {
            paint_video_placeholder(
                ui,
                rect,
                vid,
                fx.and_then(|f| f.placeholder_url),
                0.0,
                cache,
            );
        } else {
            ui.painter()
                .rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
        }
        if phase.is_active() {
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 110));
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Loading...",
                egui::FontId::proportional(15.0),
                Color32::from_gray(235),
            );
        }
    }
    // Single shared-element morph surface (card -> watch, mini -> watch, audio mini -> watch):
    // interpolates position, size and corner radius with smoothstep using the same clock
    // as destination controls fade-in.
    if let Some(fx) = fx
        && !fx.suppress_thumb
        && let Some(from) = fx.morph_from
        && !pip_open
    {
        let t = fx.morph_t;
        let target = if audio_only { stage_rect } else { rect };
        let m_rect = egui::Rect::from_min_max(
            lerp_point(from.min, target.min, t),
            lerp_point(from.max, target.max, t),
        );
        if t < 1.0 {
            let r_px = (fx.morph_start_radius * (1.0 - t)).max(0.0).round() as u8;
            let rounding = if fx.morph_top_corners_only {
                egui::CornerRadius {
                    nw: r_px,
                    ne: r_px,
                    sw: 0,
                    se: 0,
                }
            } else {
                egui::CornerRadius::same(r_px)
            };
            if !audio_only && let Some(id) = tex_id {
                egui::Image::new(egui::load::SizedTexture::new(id, m_rect.size()))
                    .corner_radius(rounding)
                    .paint_at(ui, m_rect);
            } else if let (Some(cache), Some(url)) = (
                thumbs.as_mut(),
                fx.placeholder_url.filter(|u| !u.is_empty()),
            ) {
                if fx.morph_square_crop {
                    if let Some((tid, sz)) = cache.texture(ui, m_rect, url) {
                        egui::Image::new(egui::load::SizedTexture::new(tid, m_rect.size()))
                            .uv(square_crop_uv(sz))
                            .corner_radius(rounding)
                            .paint_at(ui, m_rect);
                    } else {
                        ui.painter()
                            .rect_filled(m_rect, rounding, ui.visuals().faint_bg_color);
                    }
                } else if let Some((tid, sz)) = cache.texture(ui, m_rect, url) {
                    egui::Image::new(egui::load::SizedTexture::new(tid, m_rect.size()))
                        .uv(super::shorts::cover_uv(sz, m_rect.size()))
                        .corner_radius(rounding)
                        .paint_at(ui, m_rect);
                } else {
                    ui.painter()
                        .rect_filled(m_rect, rounding, ui.visuals().faint_bg_color);
                }
            } else {
                ui.painter()
                    .rect_filled(m_rect, rounding, ui.visuals().faint_bg_color);
            }
        }
    }
    if !audio_only
        && !pip_open
        && !caption_cues.is_empty()
        && let Some(sub) = active_caption(caption_cues, (time_pos.max(0.0) * 1000.0) as u64)
    {
        paint_caption_overlay_styled(ui, rect, &sub, sub_scale, sub_margin, sub_alpha);
    }
    if resp.double_clicked() {
        acts.push(UiAction::ToggleFullscreen);
    } else if resp.clicked() {
        if pip_open {
            acts.push(UiAction::ReturnToWatch);
        } else {
            acts.push(UiAction::TogglePause);
        }
    }
    if scroll_wheel_volume && !pip_open && resp.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() >= 1.0 {
            let step = if scroll_y > 0.0 { 5.0 } else { -5.0 };
            acts.push(UiAction::SetVolume((volume + step).clamp(0.0, 100.0)));
        }
    }
    resp.context_menu(|ui| {
        if ui.button(if paused { "Play" } else { "Pause" }).clicked() {
            acts.push(UiAction::TogglePause);
            ui.close();
        }
        if ui.button(if muted { "Unmute" } else { "Mute" }).clicked() {
            acts.push(UiAction::ToggleMute);
            ui.close();
        }
        ui.separator();
        if ui
            .button(if pip_open {
                "Return from Picture-in-Picture"
            } else {
                "Picture-in-Picture"
            })
            .clicked()
        {
            acts.push(if pip_open {
                UiAction::ReturnToWatch
            } else {
                UiAction::TogglePip
            });
            ui.close();
        }
        if ui
            .button(if audio_only {
                "Switch to Video Mode"
            } else {
                "Audio-Only Mode"
            })
            .clicked()
        {
            acts.push(UiAction::ToggleAudioOnly);
            ui.close();
        }
        if ui.button("Toggle Fullscreen").clicked() {
            acts.push(UiAction::ToggleFullscreen);
            ui.close();
        }
        if ui
            .selectable_label(always_on_top, "Always on Top")
            .clicked()
        {
            acts.push(UiAction::ToggleAlwaysOnTop);
            ui.close();
        }
        ui.separator();
        if ui.button("Capture Screenshot").clicked() {
            acts.push(UiAction::TakeScreenshot);
            ui.close();
        }
        if ui.button("Stats for Nerds").clicked() {
            acts.push(UiAction::ToggleStats);
            ui.close();
        }
        if let Some(vid) = video_id {
            ui.separator();
            if ui.button(tr!(phase6_copy_link)).clicked() {
                acts.push(UiAction::CopyVideoLink {
                    video_id: vid.to_owned(),
                    start: None,
                });
                ui.close();
            }
            if ui.button(tr!(phase6_copy_timestamp)).clicked() {
                acts.push(UiAction::CopyVideoLink {
                    video_id: vid.to_owned(),
                    start: Some(time_pos.max(0.0) as u64),
                });
                ui.close();
            }
        }
    });
}

/// FP4.5A: the audio-style bottom bar, now reserved for the Audio-Only and
/// Picture-in-Picture browsing states (normal video playback browsing is
/// owned by [`mini_player_window`]). It keeps its pre-FP4.5A controls in
/// those states: Return to Watch, transport, PiP/Audio toggles and Close.
pub fn mini_player_bar(
    ui: &mut Ui,
    title: &str,
    status: &PlaybackStatus,
    pip_open: bool,
    audio_only: bool,
    acts: &mut Vec<UiAction>,
) {
    // Reserve the final height immediately so a resize never shifts a pressed button.
    let height = if ui.available_width() < 650.0 {
        110.0
    } else {
        76.0
    };
    egui::Panel::bottom("mini-bar")
        .exact_size(height)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Return to Watch").clicked() {
                            acts.push(UiAction::ReturnToWatch);
                        }
                        if super::icons::Icon::PrevTrack.button(ui, "Previous") {
                            acts.push(UiAction::PrevQueue);
                        }
                        if ui
                            .button(if status.paused { "Play" } else { "Pause" })
                            .clicked()
                        {
                            acts.push(UiAction::TogglePause);
                        }
                        if super::icons::Icon::NextTrack.button(ui, "Next") {
                            acts.push(UiAction::NextQueue);
                        }
                        if ui
                            .selectable_label(pip_open, "PiP")
                            .on_hover_text("Toggle Picture-in-Picture window")
                            .clicked()
                        {
                            acts.push(UiAction::TogglePip);
                        }
                        if ui
                            .selectable_label(audio_only, "Audio")
                            .on_hover_text("Toggle Audio-Only mode")
                            .clicked()
                        {
                            acts.push(UiAction::ToggleAudioOnly);
                        }
                        if super::icons::Icon::Close.button(ui, "Close mini player") {
                            acts.push(UiAction::CloseMini);
                        }

                        ui.label(format!(
                            "{} / {}",
                            fmt_time(status.time_pos),
                            fmt_time(status.duration)
                        ));
                    });
                });
            });
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum MiniCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl MiniCorner {
    fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }

    fn pos_in(self, bounds: egui::Rect, size: Vec2, margin: f32) -> egui::Pos2 {
        let x = if self.is_left() {
            bounds.left() + margin
        } else {
            bounds.right() - margin - size.x
        };
        let y = if self.is_top() {
            bounds.top() + margin
        } else {
            bounds.bottom() - margin - size.y
        };
        egui::pos2(x, y)
    }

    fn nearest(center: egui::Pos2, bounds: egui::Rect) -> Self {
        let mid = bounds.center();
        match (center.x < mid.x, center.y < mid.y) {
            (true, true) => Self::TopLeft,
            (false, true) => Self::TopRight,
            (true, false) => Self::BottomLeft,
            (false, false) => Self::BottomRight,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct MiniPlayerState {
    corner: MiniCorner,
    width: f32,
    dragging: bool,
    drag_pos: egui::Pos2,
    drag_offset: Vec2,
    resizing: bool,
    resize_anchor_x: f32,
    resize_anchor_y: f32,
    resize_from_left: bool,
    last_hover_at: Option<f64>,
}

impl Default for MiniPlayerState {
    fn default() -> Self {
        Self {
            corner: MiniCorner::BottomRight,
            width: 340.0,
            dragging: false,
            drag_pos: egui::Pos2::ZERO,
            drag_offset: Vec2::ZERO,
            resizing: false,
            resize_anchor_x: 0.0,
            resize_anchor_y: 0.0,
            resize_from_left: true,
            last_hover_at: None,
        }
    }
}

fn mini_video_aspect(video_w: i64, video_h: i64) -> f32 {
    if video_w > 0 && video_h > 0 {
        (video_w as f32 / video_h as f32).clamp(0.4, 3.0)
    } else {
        16.0 / 9.0
    }
}

fn mini_card_size(
    desired_width: f32,
    bounds: egui::Rect,
    aspect: f32,
    meta_h: f32,
    margin: f32,
) -> (f32, f32) {
    let avail_w = (bounds.width() - 2.0 * margin).max(180.0);
    let min_w = 240.0_f32.min(avail_w);
    let max_stage_h = (bounds.height() - 2.0 * margin - meta_h).max(90.0);
    let max_w = avail_w.min(680.0).min(max_stage_h * aspect).max(min_w);
    let width = desired_width.clamp(min_w, max_w).round();
    let stage_h = (width / aspect).round().clamp(90.0, max_stage_h);
    (width, stage_h)
}

/// Floating corner-docked mini-player presenting the live video texture while
/// browsing. Supports dragging to snap to any of the four corners and
/// aspect-ratio-locked resizing from the inner bottom corner grip or edge,
/// while preserving the existing overlay controls (expand, mute, close,
/// centered play/pause pill, thin red scrubber, and title/channel footer).
#[allow(clippy::too_many_arguments)]
pub fn mini_player_window(
    ctx: &egui::Context,
    bounds: egui::Rect,
    title: &str,
    channel: &str,
    texture: Option<egui::TextureId>,
    reveal: f32,
    video_size_px: &mut [i32; 2],
    status: &PlaybackStatus,
    is_live: bool,
    acts: &mut Vec<UiAction>,
) {
    const MARGIN: f32 = 16.0;
    const META_H: f32 = 48.0;
    const RADIUS: u8 = 12;

    let viewport = ctx.input(|i| i.viewport_rect());
    let bounds = if bounds.width() >= 200.0 && bounds.height() >= 180.0 {
        bounds
    } else {
        viewport
    };
    let state_id = egui::Id::unique("mini-player-state");
    let mut state = ctx
        .data(|d| d.get_temp::<MiniPlayerState>(state_id))
        .unwrap_or_default();

    let aspect = mini_video_aspect(status.width, status.height);
    let (width, stage_h) = mini_card_size(state.width, bounds, aspect, META_H, MARGIN);
    state.width = width;
    let card_size = vec2(width, stage_h + META_H);

    // Clamp active drag position within the browse content bounds.
    let clamp_pos = |p: egui::Pos2, sz: Vec2| {
        let min_x = bounds.left() + MARGIN;
        let max_x = (bounds.right() - MARGIN - sz.x).max(min_x);
        let min_y = bounds.top() + MARGIN;
        let max_y = (bounds.bottom() - MARGIN - sz.y).max(min_y);
        egui::pos2(p.x.clamp(min_x, max_x), p.y.clamp(min_y, max_y))
    };

    let card_pos = if state.dragging {
        clamp_pos(state.drag_pos, card_size)
    } else {
        state.corner.pos_in(bounds, card_size, MARGIN)
    };

    // Show overlay icons only on hover and hide them 1 s after the cursor leaves.
    const HOVER_HOLD_SECS: f64 = 0.85;
    const HOVER_HIDE_SECS: f64 = 1.0;
    let card_bounds = egui::Rect::from_min_size(card_pos, card_size);
    let now = ctx.input(|i| i.time);
    let pointer_in_card = ctx
        .pointer_hover_pos()
        .is_some_and(|p| card_bounds.contains(p));
    let keep_controls = pointer_in_card || state.dragging || state.resizing;
    if keep_controls {
        state.last_hover_at = Some(now);
    }
    let controls_alpha = if keep_controls {
        1.0_f32
    } else if let Some(t) = state.last_hover_at {
        let elapsed = (now - t).max(0.0);
        if elapsed < HOVER_HOLD_SECS {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                HOVER_HOLD_SECS - elapsed,
            ));
            1.0
        } else if elapsed < HOVER_HIDE_SECS {
            ctx.request_repaint();
            ((HOVER_HIDE_SECS - elapsed) / (HOVER_HIDE_SECS - HOVER_HOLD_SECS)) as f32
        } else {
            0.0
        }
    } else {
        0.0
    };

    // Show a soft snap-corner guide while dragging between corners.
    if state.dragging {
        let snap = MiniCorner::nearest(card_pos + card_size * 0.5, bounds);
        let snap_pos = snap.pos_in(bounds, card_size, MARGIN);
        let snap_rect = egui::Rect::from_min_size(snap_pos, card_size);
        egui::Area::new(egui::Id::unique("mini-player-snap-preview"))
            .order(egui::Order::Middle)
            .interactable(false)
            .fixed_pos(snap_rect.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(card_size, Sense::hover());
                ui.painter().rect_filled(
                    r,
                    egui::CornerRadius::same(RADIUS),
                    Color32::from_white_alpha(12),
                );
                ui.painter().rect_stroke(
                    r,
                    egui::CornerRadius::same(RADIUS),
                    Stroke::new(1.5, Color32::from_white_alpha(70)),
                    egui::StrokeKind::Inside,
                );
            });
    }

    let seekable = status.seekable && status.duration > 0.0 && !is_live;
    let card_bg = Color32::from_rgb(20, 22, 27);
    let top_radius = egui::CornerRadius {
        nw: RADIUS,
        ne: RADIUS,
        sw: 0,
        se: 0,
    };
    let mut dragged_this_frame = false;
    let mut drag_stopped = false;
    let mut resize_active = false;
    let mut resize_stopped = false;

    let hide_media = ctx
        .data(|d| d.get_temp::<bool>(egui::Id::unique("morph-hide-mini-media")))
        .unwrap_or(false);
    let fade_card = |c: Color32| {
        if reveal >= 1.0 {
            c
        } else {
            c.gamma_multiply(reveal)
        }
    };
    egui::Area::new(egui::Id::unique("mini-player-window"))
        .order(egui::Order::Foreground)
        .fixed_pos(card_pos)
        .show(ctx, |ui| {
            ui.set_width(card_size.x);
            ui.set_height(card_size.y);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if reveal < 1.0 {
                ui.multiply_opacity(reveal);
            }

            let card_frame = egui::Frame::NONE
                .fill(fade_card(card_bg))
                .inner_margin(egui::Margin::ZERO)
                .corner_radius(egui::CornerRadius::same(RADIUS))
                .stroke(Stroke::new(1.0, fade_card(Color32::from_white_alpha(30))))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 28,
                    spread: 0,
                    color: fade_card(Color32::from_black_alpha(190)),
                });

            card_frame.show(ui, |ui| {
                // Use vertical layout allocating BOTH stage_h and META_H so the
                // card height never shrinks below the metadata footer.
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let stage_size = vec2(width, stage_h);
                    let (stage_rect, stage_resp) =
                        ui.allocate_exact_size(stage_size, Sense::click_and_drag());
                    let p = ui.painter();
                    p.rect_filled(
                        stage_rect,
                        top_radius,
                        fade_card(Color32::from_rgb(10, 11, 14)),
                    );

                    // Locked aspect fills the stage edge-to-edge; rounded top corners
                    // keep the video neatly tucked inside the card border.
                    let draw = fit_aspect(stage_size, status.width, status.height);
                    if draw.x > 0.0 && draw.y > 0.0 {
                        let ppp = ui.ctx().pixels_per_point();
                        *video_size_px =
                            [(draw.x * ppp).round() as i32, (draw.y * ppp).round() as i32];
                    }
                    if !hide_media && let Some(texture) = texture {
                        let target = egui::Rect::from_center_size(stage_rect.center(), draw);
                        let img = egui::Image::new(egui::load::SizedTexture::new(texture, draw))
                            .corner_radius(top_radius)
                            .tint(Color32::WHITE.gamma_multiply(reveal));
                        img.paint_at(ui, target);
                    }

                    // Soft top scrim drawn alongside hover-only overlay icons.
                    if controls_alpha > 0.0 {
                        let fade = |c: Color32| {
                            if controls_alpha >= 1.0 {
                                c
                            } else {
                                c.gamma_multiply(controls_alpha)
                            }
                        };
                        let scrim_h = 46.0_f32.min(stage_rect.height() * 0.45);
                        let scrim_rect = egui::Rect::from_min_size(
                            stage_rect.min,
                            vec2(stage_rect.width(), scrim_h),
                        );
                        let mut mesh = egui::epaint::Mesh::default();
                        let top_col = fade(Color32::from_black_alpha(105));
                        let bot_col = Color32::TRANSPARENT;
                        let r_px = f32::from(RADIUS);
                        let tl = scrim_rect.left_top() + vec2(r_px * 0.35, 0.0);
                        let tr = scrim_rect.right_top() - vec2(r_px * 0.35, 0.0);
                        let i0 = mesh.vertices.len() as u32;
                        mesh.colored_vertex(tl, top_col);
                        mesh.colored_vertex(tr, top_col);
                        mesh.colored_vertex(scrim_rect.right_bottom(), bot_col);
                        mesh.colored_vertex(scrim_rect.left_bottom(), bot_col);
                        mesh.add_triangle(i0, i0 + 1, i0 + 2);
                        mesh.add_triangle(i0, i0 + 2, i0 + 3);
                        ui.painter().add(egui::Shape::mesh(mesh));
                    }

                    // Metadata footer allocated explicitly in parent layout (zero clipping).
                    let (meta_rect, meta_resp) =
                        ui.allocate_exact_size(vec2(width, META_H), Sense::drag());
                    let mp = ui.painter();
                    mp.line_segment(
                        [meta_rect.left_top(), meta_rect.right_top()],
                        Stroke::new(1.0, Color32::from_white_alpha(18)),
                    );

                    // Keep the resize grip on the inward-facing bottom corner so it
                    // never touches Expand, Mute, Close, the scrubber, or screen edges.
                    let grip_on_left = !state.corner.is_left();
                    let left_pad = if grip_on_left { 26.0 } else { 12.0 };
                    let right_pad = if grip_on_left { 12.0 } else { 26.0 };
                    let text_rect = egui::Rect::from_min_max(
                        egui::pos2(meta_rect.left() + left_pad, meta_rect.top() + 7.0),
                        egui::pos2(meta_rect.right() - right_pad, meta_rect.bottom() - 6.0),
                    );
                    let mut row = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(text_rect)
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    row.spacing_mut().item_spacing.y = 2.0;
                    row.add(
                        egui::Label::new(
                            RichText::new(title)
                                .strong()
                                .size(13.0)
                                .color(Color32::from_gray(242)),
                        )
                        .truncate(),
                    );
                    row.add(
                        egui::Label::new(
                            RichText::new(channel)
                                .size(11.5)
                                .color(Color32::from_gray(165)),
                        )
                        .truncate(),
                    );

                    // Overlay controls: Expand (top-left), Audio-Only + Mute + Close (top-right),
                    // centered Play/Pause pill, thin #FF0033 scrubber along the stage bottom.
                    mini_expand_button(ui, stage_rect, controls_alpha, acts);
                    mini_audio_only_button(ui, stage_rect, controls_alpha, acts);
                    mini_mute_button(ui, stage_rect, status.muted, controls_alpha, acts);
                    mini_close_button(ui, stage_rect, controls_alpha, acts);
                    mini_play_pause_pill(ui, stage_rect, status.paused, controls_alpha, acts);
                    mini_scrubber(ui, stage_rect, status, seekable, acts);

                    // Inward bottom corner resize grip + inner vertical edge strip.
                    let card_rect = egui::Rect::from_min_size(stage_rect.min, card_size);
                    let grip_rect = if grip_on_left {
                        egui::Rect::from_min_size(
                            egui::pos2(card_rect.left(), card_rect.bottom() - 20.0),
                            vec2(20.0, 20.0),
                        )
                    } else {
                        egui::Rect::from_min_size(
                            egui::pos2(card_rect.right() - 20.0, card_rect.bottom() - 20.0),
                            vec2(20.0, 20.0),
                        )
                    };
                    let grip_resp = ui
                        .interact(
                            grip_rect,
                            egui::Id::unique("mini-resize-grip"),
                            Sense::drag(),
                        )
                        .on_hover_text("Drag to resize (locked aspect ratio)");
                    let edge_rect = if grip_on_left {
                        egui::Rect::from_min_max(
                            egui::pos2(card_rect.left() - 2.0, card_rect.top() + 44.0),
                            egui::pos2(card_rect.left() + 6.0, card_rect.bottom() - 20.0),
                        )
                    } else {
                        egui::Rect::from_min_max(
                            egui::pos2(card_rect.right() - 6.0, card_rect.top() + 44.0),
                            egui::pos2(card_rect.right() + 2.0, card_rect.bottom() - 20.0),
                        )
                    };
                    let edge_resp = ui.interact(
                        edge_rect,
                        egui::Id::unique("mini-resize-edge"),
                        Sense::drag(),
                    );
                    if grip_resp.hovered() || grip_resp.dragged() {
                        ui.ctx().set_cursor_icon(if grip_on_left {
                            egui::CursorIcon::ResizeNeSw
                        } else {
                            egui::CursorIcon::ResizeNwSe
                        });
                    } else if edge_resp.hovered() || edge_resp.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                    // Subtle diagonal resize lines in the free inner bottom corner.
                    let g_col = if grip_resp.hovered() || grip_resp.dragged() {
                        Color32::from_gray(230)
                    } else {
                        Color32::from_white_alpha(90)
                    };
                    let gp = ui.painter();
                    let gs = Stroke::new(1.2, g_col);
                    for d in [5.0_f32, 9.5_f32] {
                        if grip_on_left {
                            gp.line_segment(
                                [
                                    egui::pos2(
                                        card_rect.left() + 5.0,
                                        card_rect.bottom() - 5.0 - d,
                                    ),
                                    egui::pos2(
                                        card_rect.left() + 5.0 + d,
                                        card_rect.bottom() - 5.0,
                                    ),
                                ],
                                gs,
                            );
                        } else {
                            gp.line_segment(
                                [
                                    egui::pos2(
                                        card_rect.right() - 5.0 - d,
                                        card_rect.bottom() - 5.0,
                                    ),
                                    egui::pos2(
                                        card_rect.right() - 5.0,
                                        card_rect.bottom() - 5.0 - d,
                                    ),
                                ],
                                gs,
                            );
                        }
                    }

                    // Handle resize before move so grabbing the grip never drags the card.
                    let started_resize = grip_resp.drag_started_by(egui::PointerButton::Primary)
                        || edge_resp.drag_started_by(egui::PointerButton::Primary);
                    let dragging_resize = grip_resp.dragged_by(egui::PointerButton::Primary)
                        || edge_resp.dragged_by(egui::PointerButton::Primary);
                    if started_resize {
                        state.resizing = true;
                        state.dragging = false;
                        state.resize_from_left = grip_on_left;
                        state.resize_anchor_x = if grip_on_left {
                            card_rect.right()
                        } else {
                            card_rect.left()
                        };
                        state.resize_anchor_y = if state.corner.is_top() {
                            card_rect.top()
                        } else {
                            card_rect.bottom()
                        };
                    }
                    if dragging_resize && state.resizing {
                        resize_active = true;
                        if let Some(pointer) = ui.ctx().pointer_latest_pos() {
                            let new_w = if state.resize_from_left {
                                state.resize_anchor_x - pointer.x
                            } else {
                                pointer.x - state.resize_anchor_x
                            };
                            let (clamped_w, _) =
                                mini_card_size(new_w, bounds, aspect, META_H, MARGIN);
                            state.width = clamped_w;
                        }
                    }
                    if grip_resp.drag_stopped() || edge_resp.drag_stopped() {
                        resize_stopped = true;
                    }

                    // Handle dragging to move between the four corners (from stage or footer).
                    if !state.resizing {
                        let started_move = stage_resp.drag_started_by(egui::PointerButton::Primary)
                            || meta_resp.drag_started_by(egui::PointerButton::Primary);
                        let dragging_move = stage_resp.dragged_by(egui::PointerButton::Primary)
                            || meta_resp.dragged_by(egui::PointerButton::Primary);
                        if started_move && let Some(origin) = ui.input(|i| i.pointer.press_origin())
                        {
                            state.dragging = true;
                            state.drag_offset = origin - card_rect.min;
                            state.drag_pos = card_rect.min;
                        }
                        if dragging_move && state.dragging {
                            dragged_this_frame = true;
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                            if let Some(pointer) = ui.ctx().pointer_latest_pos() {
                                state.drag_pos = clamp_pos(pointer - state.drag_offset, card_size);
                            }
                        }
                        if stage_resp.drag_stopped() || meta_resp.drag_stopped() {
                            drag_stopped = true;
                        }
                    }

                    // Clicking the video surface (without dragging) toggles play/pause.
                    if stage_resp.clicked() && !state.dragging && !drag_stopped {
                        acts.push(UiAction::TogglePause);
                    }
                });
            });
        });

    if state.dragging
        && (drag_stopped || (!dragged_this_frame && !ctx.input(|i| i.pointer.primary_down())))
    {
        let final_rect = egui::Rect::from_min_size(clamp_pos(state.drag_pos, card_size), card_size);
        state.corner = MiniCorner::nearest(final_rect.center(), bounds);
        state.dragging = false;
    }
    if resize_stopped
        || (state.resizing && !resize_active && !ctx.input(|i| i.pointer.primary_down()))
    {
        state.resizing = false;
    }
    let stage_bounds = egui::Rect::from_min_size(card_pos, vec2(width, stage_h));
    ctx.data_mut(|d| {
        d.insert_temp(state_id, state);
        d.insert_temp(egui::Id::unique("mini-player-last-rect"), card_bounds);
        d.insert_temp(
            egui::Id::unique("mini-player-last-stage-rect"),
            stage_bounds,
        );
    });
}

/// Measured `(card_rect, stage_rect)` for the video mini-player using live state
/// and actual browse bounds (zero hardcoded destination geometry).
pub fn video_mini_card_rect(
    ctx: &egui::Context,
    bounds: egui::Rect,
    video_w: i64,
    video_h: i64,
) -> Option<(egui::Rect, egui::Rect)> {
    const MARGIN: f32 = 16.0;
    const META_H: f32 = 48.0;
    if bounds.width() < 200.0 || bounds.height() < 180.0 {
        return None;
    }
    let state = ctx
        .data(|d| d.get_temp::<MiniPlayerState>(egui::Id::unique("mini-player-state")))
        .unwrap_or_default();
    let aspect = mini_video_aspect(video_w, video_h);
    let (width, stage_h) = mini_card_size(state.width, bounds, aspect, META_H, MARGIN);
    let card_size = vec2(width, stage_h + META_H);
    let pos = state.corner.pos_in(bounds, card_size, MARGIN);
    Some((
        egui::Rect::from_min_size(pos, card_size),
        egui::Rect::from_min_size(pos, vec2(width, stage_h)),
    ))
}

/// Measured `(card_rect, cd_rect)` for the audio mini-player using live state
/// and actual browse bounds (zero hardcoded destination geometry).
pub fn audio_mini_card_rect(
    ctx: &egui::Context,
    bounds: egui::Rect,
) -> Option<(egui::Rect, egui::Rect)> {
    const CARD_H: f32 = 82.0;
    const CD_DIAM: f32 = 64.0;
    const PAD: f32 = 9.0;
    if bounds.width() < 200.0 || bounds.height() < 120.0 {
        return None;
    }
    let state = ctx
        .data(|d| d.get_temp::<AudioMiniState>(egui::Id::unique("audio-mini-player-state")))
        .unwrap_or_default();
    let card_w = 292.0_f32.min((bounds.width() - 24.0).max(200.0));
    let min_y = bounds.top() + 12.0;
    let max_y = (bounds.bottom() - CARD_H - 12.0).max(min_y);
    let y = state
        .y_pos
        .unwrap_or(bounds.bottom() - CARD_H - 20.0)
        .clamp(min_y, max_y);
    let x = if state.wall == AudioMiniWall::Right {
        (bounds.right() - card_w).max(bounds.left())
    } else {
        bounds.left()
    };
    let card = egui::Rect::from_min_size(egui::pos2(x, y), vec2(card_w, CARD_H));
    let cd_x = if state.wall == AudioMiniWall::Right {
        card.left() + PAD
    } else {
        card.right() - PAD - CD_DIAM
    };
    let cd = egui::Rect::from_min_size(
        egui::pos2(cd_x, card.center().y - CD_DIAM * 0.5),
        vec2(CD_DIAM, CD_DIAM),
    );
    Some((card, cd))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum AudioMiniWall {
    Left,
    #[default]
    Right,
}

#[derive(Debug, Clone, Copy)]
struct AudioMiniState {
    wall: AudioMiniWall,
    y_pos: Option<f32>,
    dock_anim_x: Option<f32>,
    dragging: bool,
    drag_pos: egui::Pos2,
    drag_offset: Vec2,
    disc_angle: f32,
    last_hover_at: Option<f64>,
    hover_t: f32,
}

impl Default for AudioMiniState {
    fn default() -> Self {
        Self {
            wall: AudioMiniWall::Right,
            y_pos: None,
            dock_anim_x: None,
            dragging: false,
            drag_pos: egui::Pos2::ZERO,
            drag_offset: Vec2::ZERO,
            disc_angle: 0.0,
            last_hover_at: None,
            hover_t: 0.0,
        }
    }
}

/// Edge-docked audio-only mini-player presenting a rotating circular CD crop
/// of the video thumbnail alongside title/channel metadata, attached flush to
/// the left or right wall with the CD always facing inward.
#[allow(clippy::too_many_arguments)]
pub fn audio_mini_player_window(
    ctx: &egui::Context,
    bounds: egui::Rect,
    video_id: &str,
    title: &str,
    channel: &str,
    thumbs: &mut ThumbCache,
    reveal: f32,
    status: &PlaybackStatus,
    is_live: bool,
    acts: &mut Vec<UiAction>,
) {
    const CARD_H: f32 = 82.0;
    const CD_DIAM: f32 = 64.0;
    const PAD: f32 = 9.0;
    const RADIUS: u8 = 41;
    const POP_W: f32 = 130.0;
    const POP_H: f32 = 28.0;
    const POP_GAP: f32 = 8.0;
    const HOVER_HOLD_SECS: f64 = 0.85;
    const HOVER_HIDE_SECS: f64 = 1.0;

    let viewport = ctx.input(|i| i.viewport_rect());
    let bounds = if bounds.width() >= 200.0 && bounds.height() >= 120.0 {
        bounds
    } else {
        viewport
    };
    let card_w = 292.0_f32.min((bounds.width() - 24.0).max(200.0));
    let card_size = vec2(card_w, CARD_H);

    let (now, dt, pointer_hover, pointer_down) = ctx.input(|i| {
        (
            i.time,
            i.stable_dt.clamp(0.0, 0.1),
            i.pointer.hover_pos(),
            i.pointer.primary_down(),
        )
    });

    let state_id = egui::Id::unique("audio-mini-player-state");
    let mut state = ctx
        .data(|d| d.get_temp::<AudioMiniState>(state_id))
        .unwrap_or_default();

    let clamp_y = |y: f32| {
        let min_y = bounds.top() + 12.0;
        let max_y = (bounds.bottom() - CARD_H - 12.0).max(min_y);
        y.clamp(min_y, max_y)
    };
    let clamp_pos = |p: egui::Pos2| {
        let min_x = bounds.left();
        let max_x = (bounds.right() - card_w).max(min_x);
        egui::pos2(p.x.clamp(min_x, max_x), clamp_y(p.y))
    };

    let target_x = if state.wall == AudioMiniWall::Right {
        (bounds.right() - card_w).max(bounds.left())
    } else {
        bounds.left()
    };
    let target_y = clamp_y(state.y_pos.unwrap_or(bounds.bottom() - CARD_H - 20.0));
    state.y_pos = Some(target_y);

    let card_pos = if state.dragging {
        clamp_pos(state.drag_pos)
    } else {
        let x = match state.dock_anim_x {
            Some(cur) if (target_x - cur).abs() > 0.5 => {
                let next = cur + (target_x - cur) * (1.0 - (-18.0 * dt).exp());
                ctx.request_repaint();
                next
            }
            _ => target_x,
        };
        state.dock_anim_x = Some(x);
        egui::pos2(x, target_y)
    };
    let card_bounds = egui::Rect::from_min_size(card_pos, card_size);

    let active_wall = if state.dragging {
        if card_bounds.center().x < bounds.center().x {
            AudioMiniWall::Left
        } else {
            AudioMiniWall::Right
        }
    } else {
        state.wall
    };
    let dock_right = active_wall == AudioMiniWall::Right;

    // Spin the CD smoothly only while actively playing (0 Hz idle when paused).
    let spinning = !status.paused && status.phase == PlaybackPhase::Playing;
    if spinning {
        state.disc_angle = (state.disc_angle + dt * 0.55) % std::f32::consts::TAU;
        ctx.request_repaint();
    }

    // Popover sits above the card unless near the top edge of `bounds`.
    let pop_above = card_bounds.top() - POP_GAP - POP_H >= bounds.top();
    let pop_x = if dock_right {
        (card_bounds.right() - POP_W - 8.0).clamp(bounds.left(), (bounds.right() - POP_W).max(0.0))
    } else {
        (card_bounds.left() + 8.0).clamp(bounds.left(), (bounds.right() - POP_W).max(0.0))
    };
    let pop_base_y = if pop_above {
        card_bounds.top() - POP_GAP - POP_H
    } else {
        card_bounds.bottom() + POP_GAP
    };
    let pop_hit_rect = egui::Rect::from_min_size(egui::pos2(pop_x, pop_base_y), vec2(POP_W, POP_H));
    let bridge_rect = if pop_above {
        egui::Rect::from_min_max(
            egui::pos2(pop_hit_rect.left(), pop_hit_rect.bottom()),
            egui::pos2(pop_hit_rect.right(), card_bounds.top()),
        )
    } else {
        egui::Rect::from_min_max(
            egui::pos2(pop_hit_rect.left(), card_bounds.bottom()),
            egui::pos2(pop_hit_rect.right(), pop_hit_rect.top()),
        )
    };

    let hovering_any = pointer_hover.is_some_and(|p| {
        card_bounds.contains(p)
            || (state.hover_t > 0.01 && (pop_hit_rect.contains(p) || bridge_rect.contains(p)))
    });
    let keep_open = hovering_any || state.dragging;
    if keep_open {
        state.last_hover_at = Some(now);
    }
    let target_t = if keep_open {
        1.0_f32
    } else if let Some(t) = state.last_hover_at {
        let elapsed = (now - t).max(0.0);
        if elapsed < HOVER_HOLD_SECS {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                HOVER_HOLD_SECS - elapsed,
            ));
            1.0
        } else if elapsed < HOVER_HIDE_SECS {
            ctx.request_repaint();
            ((HOVER_HIDE_SECS - elapsed) / (HOVER_HIDE_SECS - HOVER_HOLD_SECS)) as f32
        } else {
            0.0
        }
    } else {
        0.0
    };
    // Smooth fluid entrance; exit matches the exact 1 s linger ramp.
    if keep_open && state.hover_t < 1.0 {
        state.hover_t = (state.hover_t + dt / 0.16).min(1.0);
        ctx.request_repaint();
    } else if !keep_open {
        state.hover_t = target_t;
    }
    let eased_hover = super::design::ease_out_cubic(state.hover_t);
    let card_alpha = reveal.clamp(0.0, 1.0);
    let fade_card = |c: Color32| {
        if card_alpha >= 1.0 {
            c
        } else {
            c.gamma_multiply(card_alpha)
        }
    };

    // Wall-snap preview while dragging between left and right walls.
    if state.dragging {
        let snap_x = if dock_right {
            (bounds.right() - card_w).max(bounds.left())
        } else {
            bounds.left()
        };
        let snap_rect = egui::Rect::from_min_size(egui::pos2(snap_x, card_pos.y), card_size);
        let snap_radius = if dock_right {
            egui::CornerRadius {
                nw: RADIUS,
                ne: 0,
                sw: RADIUS,
                se: 0,
            }
        } else {
            egui::CornerRadius {
                nw: 0,
                ne: RADIUS,
                sw: 0,
                se: RADIUS,
            }
        };
        egui::Area::new(egui::Id::unique("audio-mini-snap-preview"))
            .order(egui::Order::Middle)
            .interactable(false)
            .fixed_pos(snap_rect.min)
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(card_size, Sense::hover());
                ui.painter()
                    .rect_filled(r, snap_radius, Color32::from_white_alpha(12));
                ui.painter().rect_stroke(
                    r,
                    snap_radius,
                    Stroke::new(1.5, Color32::from_white_alpha(65)),
                    egui::StrokeKind::Inside,
                );
            });
    }

    let card_radius = if dock_right {
        egui::CornerRadius {
            nw: RADIUS,
            ne: 0,
            sw: RADIUS,
            se: 0,
        }
    } else {
        egui::CornerRadius {
            nw: 0,
            ne: RADIUS,
            sw: 0,
            se: RADIUS,
        }
    };
    let card_bg = Color32::from_rgb(20, 22, 27);
    let seekable = status.seekable && status.duration > 0.0 && !is_live;
    let mut dragged_this_frame = false;
    let mut drag_stopped = false;

    let thumb_url = if crate::api::is_video_id(video_id) {
        format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg")
    } else {
        String::new()
    };

    egui::Area::new(egui::Id::unique("audio-mini-player-window"))
        .order(egui::Order::Foreground)
        .fixed_pos(card_pos)
        .show(ctx, |ui| {
            ui.set_width(card_w);
            ui.set_height(CARD_H);
            let frame = egui::Frame::NONE
                .fill(fade_card(card_bg))
                .inner_margin(egui::Margin::ZERO)
                .corner_radius(card_radius)
                .stroke(Stroke::new(1.0, fade_card(Color32::from_white_alpha(30))))
                .shadow(egui::Shadow {
                    offset: [0, 6],
                    blur: 24,
                    spread: 0,
                    color: fade_card(Color32::from_black_alpha(185)),
                });
            frame.show(ui, |ui| {
                let (rect, card_resp) = ui.allocate_exact_size(card_size, Sense::click_and_drag());
                // Right wall -> [CD][metadata]; Left wall -> [metadata][CD].
                let cd_x = if dock_right {
                    rect.left() + PAD
                } else {
                    rect.right() - PAD - CD_DIAM
                };
                let cd_rect = egui::Rect::from_min_size(
                    egui::pos2(cd_x, rect.center().y - CD_DIAM * 0.5),
                    vec2(CD_DIAM, CD_DIAM),
                );
                let meta_rect = if dock_right {
                    egui::Rect::from_min_max(
                        egui::pos2(cd_rect.right() + 11.0, rect.top() + 13.0),
                        egui::pos2(rect.right() - 12.0, rect.bottom() - 12.0),
                    )
                } else {
                    egui::Rect::from_min_max(
                        egui::pos2(rect.left() + 12.0, rect.top() + 13.0),
                        egui::pos2(cd_rect.left() - 11.0, rect.bottom() - 12.0),
                    )
                };

                // Rotating circular CD crop of the video thumbnail.
                let hide_cd = ctx
                    .data(|d| d.get_temp::<bool>(egui::Id::unique("morph-hide-mini-media")))
                    .unwrap_or(false);
                let thumb = thumbs.texture(ui, cd_rect, &thumb_url);
                if !hide_cd {
                    draw_rotating_cd(
                        ui.painter(),
                        cd_rect.center(),
                        CD_DIAM * 0.5,
                        state.disc_angle,
                        thumb,
                        card_bg,
                        card_alpha,
                    );
                }

                // Metadata column mirrored to match the docked wall.
                let align = if dock_right {
                    egui::Align::LEFT
                } else {
                    egui::Align::RIGHT
                };
                let mut meta_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(meta_rect)
                        .layout(egui::Layout::top_down(align)),
                );
                meta_ui.spacing_mut().item_spacing.y = 2.0;
                meta_ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .strong()
                            .size(13.0)
                            .color(fade_card(Color32::from_gray(242))),
                    )
                    .truncate(),
                );
                meta_ui.add(
                    egui::Label::new(
                        RichText::new(channel)
                            .size(11.5)
                            .color(fade_card(Color32::from_gray(165))),
                    )
                    .truncate(),
                );
                meta_ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "{} / {}",
                            fmt_time(status.time_pos),
                            fmt_time(status.duration)
                        ))
                        .size(10.5)
                        .color(fade_card(Color32::from_gray(135))),
                    )
                    .truncate(),
                );

                // Thin #FF0033 seekbar along the straight bottom edge beside the CD.
                let scrub_rect = if dock_right {
                    egui::Rect::from_min_max(
                        egui::pos2(cd_rect.center().x + 8.0, rect.bottom() - 10.0),
                        egui::pos2(rect.right(), rect.bottom()),
                    )
                } else {
                    egui::Rect::from_min_max(
                        egui::pos2(rect.left(), rect.bottom() - 10.0),
                        egui::pos2(cd_rect.center().x - 8.0, rect.bottom()),
                    )
                };
                audio_scrubber(ui, scrub_rect, status, seekable, acts);

                // Hover-only Play/Pause button centered on the rotating CD.
                let cd_resp = ui
                    .interact(
                        cd_rect,
                        egui::Id::unique("audio-mini-cd-play"),
                        Sense::click_and_drag(),
                    )
                    .on_hover_text("Play/Pause");
                let play_label = if status.paused { "Play" } else { "Pause" };
                cd_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, play_label)
                });
                if eased_hover > 0.01 {
                    let a = eased_hover * card_alpha;
                    let fade_h = |c: Color32| {
                        if a >= 1.0 { c } else { c.gamma_multiply(a) }
                    };
                    let btn_r = 15.0 + 4.0 * eased_hover;
                    let bg = fade_h(if cd_resp.hovered() {
                        Color32::from_black_alpha(175)
                    } else {
                        Color32::from_black_alpha(120)
                    });
                    let p = ui.painter();
                    let c = cd_rect.center();
                    p.circle_filled(c, btn_r, bg);
                    p.circle_stroke(
                        c,
                        btn_r,
                        Stroke::new(
                            1.0,
                            fade_h(Color32::from_white_alpha(if cd_resp.hovered() {
                                90
                            } else {
                                56
                            })),
                        ),
                    );
                    let col = fade_h(Color32::from_gray(246));
                    if status.paused {
                        p.add(egui::Shape::convex_polygon(
                            vec![
                                c + vec2(-4.0, -7.0),
                                c + vec2(7.5, 0.0),
                                c + vec2(-4.0, 7.0),
                            ],
                            col,
                            Stroke::NONE,
                        ));
                    } else {
                        p.rect_filled(
                            egui::Rect::from_center_size(c + vec2(-4.2, 0.0), vec2(3.6, 12.0)),
                            1.0,
                            col,
                        );
                        p.rect_filled(
                            egui::Rect::from_center_size(c + vec2(4.2, 0.0), vec2(3.6, 12.0)),
                            1.0,
                            col,
                        );
                    }
                }

                // Dragging from either the metadata pill or the CD moves vertically
                // and snaps flush to either the left or right wall on release.
                let started_move = card_resp.drag_started_by(egui::PointerButton::Primary)
                    || cd_resp.drag_started_by(egui::PointerButton::Primary);
                let dragging_move = card_resp.dragged_by(egui::PointerButton::Primary)
                    || cd_resp.dragged_by(egui::PointerButton::Primary);
                if started_move && let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                    state.dragging = true;
                    state.drag_offset = origin - rect.min;
                    state.drag_pos = rect.min;
                }
                if dragging_move && state.dragging {
                    dragged_this_frame = true;
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    if let Some(pointer) = ui.ctx().pointer_latest_pos() {
                        state.drag_pos = clamp_pos(pointer - state.drag_offset);
                    }
                }
                if card_resp.drag_stopped() || cd_resp.drag_stopped() {
                    drag_stopped = true;
                }

                // Click on CD toggles Play/Pause; click on metadata expands to Watch.
                if cd_resp.clicked() && !state.dragging && !drag_stopped {
                    acts.push(UiAction::TogglePause);
                } else if card_resp.clicked() && !state.dragging && !drag_stopped {
                    acts.push(UiAction::ReturnToWatchMorph { from: cd_rect });
                }
            });
        });

    // Fluid hover popover icons (Expand, Video mode, Mute/Unmute, Close) — no pill container.
    if eased_hover > 0.01 {
        let slide = (1.0 - eased_hover) * if pop_above { 10.0 } else { -10.0 };
        let pop_pos = egui::pos2(pop_x, pop_base_y + slide);
        let a = eased_hover * card_alpha;
        egui::Area::new(egui::Id::unique("audio-mini-popover"))
            .order(egui::Order::Tooltip)
            .fixed_pos(pop_pos)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::ZERO)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if audio_popover_button(
                                ui,
                                "audio-mini-expand",
                                "Expand",
                                a,
                                |p, c, r, col| {
                                    let outer =
                                        egui::Rect::from_center_size(c, vec2(r * 3.0, r * 2.1));
                                    p.rect_stroke(
                                        outer,
                                        1.4,
                                        Stroke::new(1.4, col),
                                        egui::StrokeKind::Middle,
                                    );
                                    let inner = egui::Rect::from_min_size(
                                        outer.min
                                            + vec2(outer.width() * 0.14, outer.height() * 0.18),
                                        vec2(outer.width() * 0.32, outer.height() * 0.34),
                                    );
                                    p.rect_filled(inner, 1.0, col);
                                },
                            ) {
                                let cd_x = if dock_right {
                                    card_bounds.left() + PAD
                                } else {
                                    card_bounds.right() - PAD - CD_DIAM
                                };
                                let cd = egui::Rect::from_min_size(
                                    egui::pos2(cd_x, card_bounds.center().y - CD_DIAM * 0.5),
                                    vec2(CD_DIAM, CD_DIAM),
                                );
                                acts.push(UiAction::ReturnToWatchMorph { from: cd });
                            }
                            if audio_popover_button(
                                ui,
                                "audio-mini-video",
                                "Switch to Video mode",
                                a,
                                draw_video_icon,
                            ) {
                                acts.push(UiAction::ToggleAudioOnly);
                            }
                            let mute_label = if status.muted { "Unmute" } else { "Mute" };
                            if audio_popover_button(
                                ui,
                                "audio-mini-mute",
                                mute_label,
                                a,
                                |p, c, r, col| draw_mute_icon(p, c, r, col, status.muted),
                            ) {
                                acts.push(UiAction::ToggleMute);
                            }
                            if audio_popover_button(
                                ui,
                                "audio-mini-close",
                                "Close mini player",
                                a,
                                |p, c, r, col| {
                                    p.line_segment(
                                        [c + vec2(-r, -r), c + vec2(r, r)],
                                        Stroke::new(1.5, col),
                                    );
                                    p.line_segment(
                                        [c + vec2(-r, r), c + vec2(r, -r)],
                                        Stroke::new(1.5, col),
                                    );
                                },
                            ) {
                                acts.push(UiAction::CloseMini);
                            }
                        });
                    });
            });
    }

    if state.dragging && (drag_stopped || (!dragged_this_frame && !pointer_down)) {
        let final_rect = egui::Rect::from_min_size(clamp_pos(state.drag_pos), card_size);
        state.wall = if final_rect.center().x < bounds.center().x {
            AudioMiniWall::Left
        } else {
            AudioMiniWall::Right
        };
        state.y_pos = Some(final_rect.top());
        state.dock_anim_x = Some(final_rect.left());
        state.dragging = false;
    }

    let cd_x = if active_wall == AudioMiniWall::Right {
        card_bounds.left() + PAD
    } else {
        card_bounds.right() - PAD - CD_DIAM
    };
    let cd_bounds = egui::Rect::from_min_size(
        egui::pos2(cd_x, card_bounds.center().y - CD_DIAM * 0.5),
        vec2(CD_DIAM, CD_DIAM),
    );
    ctx.data_mut(|d| {
        d.insert_temp(state_id, state);
        d.insert_temp(egui::Id::unique("audio-mini-last-rect"), card_bounds);
        d.insert_temp(egui::Id::unique("audio-mini-last-cd-rect"), cd_bounds);
    });
}

fn draw_rotating_cd(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    angle: f32,
    thumb: Option<(egui::TextureId, Vec2)>,
    hole_bg: Color32,
    alpha: f32,
) {
    let fade = |c: Color32| {
        if alpha >= 1.0 {
            c
        } else {
            c.gamma_multiply(alpha)
        }
    };
    const SEGS: usize = 40;
    if let Some((tex_id, size)) = thumb {
        let (half_u, half_v) = if size.x >= size.y && size.x > 0.0 {
            (0.5 * (size.y / size.x), 0.5)
        } else if size.y > 0.0 {
            (0.5, 0.5 * (size.x / size.y))
        } else {
            (0.5, 0.5)
        };
        let tint = fade(Color32::WHITE);
        let mut mesh = egui::epaint::Mesh::with_texture(tex_id);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center,
            uv: egui::pos2(0.5, 0.5),
            color: tint,
        });
        for i in 0..SEGS {
            let theta = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
            let pos = center + vec2(theta.cos() * radius, theta.sin() * radius);
            let uv_angle = theta - angle;
            let uv = egui::pos2(0.5 + uv_angle.cos() * half_u, 0.5 + uv_angle.sin() * half_v);
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv,
                color: tint,
            });
        }
        for i in 0..SEGS {
            let a = (i + 1) as u32;
            let b = ((i + 1) % SEGS + 1) as u32;
            mesh.indices.extend_from_slice(&[0, a, b]);
        }
        painter.add(egui::Shape::mesh(mesh));
    } else {
        painter.circle_filled(center, radius, fade(Color32::from_rgb(38, 42, 52)));
    }
    // Subtle vinyl/CD grooves + outer rim + center spindle hole.
    painter.circle_stroke(
        center,
        radius * 0.72,
        Stroke::new(0.8, fade(Color32::from_white_alpha(28))),
    );
    painter.circle_stroke(
        center,
        radius * 0.45,
        Stroke::new(0.8, fade(Color32::from_white_alpha(22))),
    );
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.0, fade(Color32::from_white_alpha(48))),
    );
    painter.circle_filled(center, 6.5, fade(hole_bg));
    painter.circle_stroke(
        center,
        6.5,
        Stroke::new(1.0, fade(Color32::from_white_alpha(65))),
    );
}

fn draw_audio_icon(p: &egui::Painter, c: egui::Pos2, r: f32, col: Color32) {
    // Headphones arc + left/right earcups.
    let stroke = Stroke::new(1.4, col);
    let segs = 10;
    for i in 0..segs {
        let a0 = std::f32::consts::PI + (i as f32 / segs as f32) * std::f32::consts::PI;
        let a1 = std::f32::consts::PI + ((i + 1) as f32 / segs as f32) * std::f32::consts::PI;
        p.line_segment(
            [
                c + vec2(a0.cos() * r * 1.15, a0.sin() * r * 1.05 + r * 0.05),
                c + vec2(a1.cos() * r * 1.15, a1.sin() * r * 1.05 + r * 0.05),
            ],
            stroke,
        );
    }
    p.rect_filled(
        egui::Rect::from_center_size(c + vec2(-r * 1.1, r * 0.55), vec2(r * 0.65, r * 1.15)),
        1.2,
        col,
    );
    p.rect_filled(
        egui::Rect::from_center_size(c + vec2(r * 1.1, r * 0.55), vec2(r * 0.65, r * 1.15)),
        1.2,
        col,
    );
}

fn draw_video_icon(p: &egui::Painter, c: egui::Pos2, r: f32, col: Color32) {
    let body = egui::Rect::from_center_size(c + vec2(-r * 0.35, 0.0), vec2(r * 1.85, r * 1.55));
    p.rect_stroke(body, 1.5, Stroke::new(1.3, col), egui::StrokeKind::Middle);
    p.add(egui::Shape::convex_polygon(
        vec![
            c + vec2(r * 0.62, -r * 0.32),
            c + vec2(r * 1.35, -r * 0.72),
            c + vec2(r * 1.35, r * 0.72),
            c + vec2(r * 0.62, r * 0.32),
        ],
        col,
        Stroke::NONE,
    ));
}

fn draw_mute_icon(p: &egui::Painter, c: egui::Pos2, r: f32, col: Color32, muted: bool) {
    p.add(egui::Shape::convex_polygon(
        vec![
            c + vec2(-r * 1.45, -r * 0.5),
            c + vec2(-r * 0.55, -r * 0.5),
            c + vec2(r * 0.35, -r * 1.3),
            c + vec2(r * 0.35, r * 1.3),
            c + vec2(-r * 0.55, r * 0.5),
            c + vec2(-r * 1.45, r * 0.5),
        ],
        col,
        Stroke::NONE,
    ));
    let stroke = Stroke::new(1.3, col);
    if muted {
        p.line_segment(
            [c + vec2(r * 0.75, -r * 1.0), c + vec2(r * 1.85, r * 1.0)],
            stroke,
        );
    } else {
        for (dx, h) in [(0.9, 0.55), (1.55, 1.0)] {
            let mid = c + vec2(r * (dx + 0.4), 0.0);
            p.line_segment([c + vec2(r * dx, -r * h), mid], stroke);
            p.line_segment([mid, c + vec2(r * dx, r * h)], stroke);
        }
    }
}

fn audio_popover_button(
    ui: &mut Ui,
    id_str: &str,
    label: &str,
    alpha: f32,
    draw_icon: impl FnOnce(&egui::Painter, egui::Pos2, f32, Color32),
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let resp = resp.on_hover_text(label);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fade = |c: Color32| {
        if alpha >= 1.0 {
            c
        } else {
            c.gamma_multiply(alpha)
        }
    };
    let p = ui.painter();
    let radius = 14.0;
    let bg = fade(if resp.hovered() {
        Color32::from_black_alpha(165)
    } else {
        Color32::from_black_alpha(115)
    });
    p.circle_filled(rect.center(), radius, bg);
    p.circle_stroke(
        rect.center(),
        radius,
        Stroke::new(
            1.0,
            fade(Color32::from_white_alpha(if resp.hovered() {
                80
            } else {
                44
            })),
        ),
    );
    let _ = id_str;
    draw_icon(
        p,
        rect.center(),
        radius * 0.36,
        fade(Color32::from_gray(245)),
    );
    resp.clicked()
}

fn audio_scrubber(
    ui: &mut Ui,
    hit: egui::Rect,
    status: &PlaybackStatus,
    seekable: bool,
    acts: &mut Vec<UiAction>,
) {
    let track_h = 2.5;
    let resp = ui.interact(
        hit,
        egui::Id::unique("audio-mini-scrubber"),
        Sense::click_and_drag(),
    );
    let fraction = if status.duration > 0.0 {
        (status.time_pos / status.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let accent = super::design::SEEKBAR_COLOR;
    let cy = hit.bottom() - track_h * 0.5 - 1.0;
    let p = ui.painter();
    p.line_segment(
        [egui::pos2(hit.left(), cy), egui::pos2(hit.right(), cy)],
        Stroke::new(track_h, Color32::from_white_alpha(55)),
    );
    p.line_segment(
        [
            egui::pos2(hit.left(), cy),
            egui::pos2(hit.left() + fraction * hit.width(), cy),
        ],
        Stroke::new(track_h, accent),
    );
    if resp.hovered() || resp.dragged() {
        p.circle_filled(
            egui::pos2(hit.left() + fraction * hit.width(), cy),
            3.5,
            accent,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::slider(seekable, f64::from(fraction), "Seek"));
    if seekable {
        let target = |point: egui::Pos2| {
            ((point.x - hit.left()) / hit.width().max(1.0)).clamp(0.0, 1.0) as f64 * status.duration
        };
        if let Some(point) = resp.interact_pointer_pos() {
            if resp.dragged() {
                acts.push(UiAction::ScrubSeek(target(point)));
            } else if resp.clicked() {
                acts.push(UiAction::Seek(target(point)));
            }
        }
        if let Some(point) = resp.hover_pos() {
            resp.on_hover_text(fmt_time(target(point)));
        }
    }
}

/// Overlay button drawn over the mini-player stage; returns `true` on click.
fn mini_overlay_button(
    ui: &mut Ui,
    rect: egui::Rect,
    label: &str,
    alpha: f32,
    draw_icon: impl FnOnce(&egui::Painter, egui::Pos2, f32, egui::Color32),
) -> bool {
    let resp = ui
        .interact(rect, egui::Id::unique(label), Sense::click())
        .on_hover_text(label);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if alpha > 0.0 {
        let fade = |c: Color32| {
            if alpha >= 1.0 {
                c
            } else {
                c.gamma_multiply(alpha)
            }
        };
        let p = ui.painter();
        let bg = fade(if resp.hovered() {
            Color32::from_black_alpha(165)
        } else {
            Color32::from_black_alpha(115)
        });
        let radius = rect.width().min(rect.height()) * 0.5;
        p.circle_filled(rect.center(), radius, bg);
        p.circle_stroke(
            rect.center(),
            radius,
            Stroke::new(
                1.0,
                fade(Color32::from_white_alpha(if resp.hovered() {
                    80
                } else {
                    44
                })),
            ),
        );
        let color = fade(Color32::from_gray(245));
        draw_icon(p, rect.center(), radius * 0.36, color);
    }
    resp.clicked()
}

fn mini_expand_button(ui: &mut Ui, stage: egui::Rect, alpha: f32, acts: &mut Vec<UiAction>) {
    let rect = egui::Rect::from_min_size(stage.min + vec2(10.0, 10.0), vec2(28.0, 28.0));
    let clicked = mini_overlay_button(ui, rect, "Expand", alpha, |p, c, r, color| {
        // Screen-with-corner-rect glyph (HTML reference expand icon).
        let outer = egui::Rect::from_center_size(c, vec2(r * 3.1, r * 2.2));
        p.rect_stroke(
            outer,
            1.5,
            egui::Stroke::new(1.4, color),
            egui::StrokeKind::Middle,
        );
        let inner = egui::Rect::from_min_size(
            outer.min + vec2(outer.width() * 0.14, outer.height() * 0.18),
            vec2(outer.width() * 0.32, outer.height() * 0.34),
        );
        p.rect_filled(inner, 1.0, color);
    });
    if clicked {
        // Reuse the existing mini -> watch shared-element morph.
        acts.push(UiAction::ReturnToWatchMorph { from: stage });
    }
}

fn mini_audio_only_button(ui: &mut Ui, stage: egui::Rect, alpha: f32, acts: &mut Vec<UiAction>) {
    let rect = egui::Rect::from_min_size(
        egui::pos2(stage.right() - 106.0, stage.top() + 10.0),
        vec2(28.0, 28.0),
    );
    let clicked = mini_overlay_button(ui, rect, "Audio-Only", alpha, draw_audio_icon);
    if clicked {
        acts.push(UiAction::ToggleAudioOnly);
    }
}

fn mini_mute_button(
    ui: &mut Ui,
    stage: egui::Rect,
    muted: bool,
    alpha: f32,
    acts: &mut Vec<UiAction>,
) {
    let rect = egui::Rect::from_min_size(
        egui::pos2(stage.right() - 72.0, stage.top() + 10.0),
        vec2(28.0, 28.0),
    );
    let label = if muted { "Unmute" } else { "Mute" };
    let clicked = mini_overlay_button(ui, rect, label, alpha, |p, c, r, color| {
        draw_mute_icon(p, c, r, color, muted);
    });
    if clicked {
        acts.push(UiAction::ToggleMute);
    }
}

fn mini_close_button(ui: &mut Ui, stage: egui::Rect, alpha: f32, acts: &mut Vec<UiAction>) {
    let rect = egui::Rect::from_min_size(
        egui::pos2(stage.right() - 38.0, stage.top() + 10.0),
        vec2(28.0, 28.0),
    );
    let clicked = mini_overlay_button(ui, rect, "Close mini player", alpha, |p, c, r, color| {
        p.line_segment(
            [c + vec2(-r, -r), c + vec2(r, r)],
            egui::Stroke::new(1.5, color),
        );
        p.line_segment(
            [c + vec2(-r, r), c + vec2(r, -r)],
            egui::Stroke::new(1.5, color),
        );
    });
    if clicked {
        acts.push(UiAction::CloseMini);
    }
}

fn mini_play_pause_pill(
    ui: &mut Ui,
    stage: egui::Rect,
    paused: bool,
    alpha: f32,
    acts: &mut Vec<UiAction>,
) {
    let rect = egui::Rect::from_center_size(stage.center(), vec2(44.0, 44.0));
    let label = if paused { "Play" } else { "Pause" };
    let resp = ui
        .interact(rect, egui::Id::unique(label), Sense::click())
        .on_hover_text("Play/Pause");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if alpha > 0.0 {
        let fade = |c: Color32| {
            if alpha >= 1.0 {
                c
            } else {
                c.gamma_multiply(alpha)
            }
        };
        let p = ui.painter();
        let bg = fade(if resp.hovered() {
            Color32::from_black_alpha(175)
        } else {
            Color32::from_black_alpha(125)
        });
        p.circle_filled(rect.center(), rect.width() * 0.5, bg);
        p.circle_stroke(
            rect.center(),
            rect.width() * 0.5,
            Stroke::new(
                1.0,
                fade(Color32::from_white_alpha(if resp.hovered() {
                    84
                } else {
                    48
                })),
            ),
        );
        let color = fade(Color32::from_gray(245));
        let c = rect.center();
        if paused {
            // Play triangle.
            p.add(egui::Shape::convex_polygon(
                vec![
                    c + vec2(-5.0, -9.0),
                    c + vec2(9.0, 0.0),
                    c + vec2(-5.0, 9.0),
                ],
                color,
                egui::Stroke::NONE,
            ));
        } else {
            p.rect_filled(
                egui::Rect::from_center_size(c + vec2(-5.5, 0.0), vec2(4.5, 15.0)),
                1.0,
                color,
            );
            p.rect_filled(
                egui::Rect::from_center_size(c + vec2(5.5, 0.0), vec2(4.5, 15.0)),
                1.0,
                color,
            );
        }
    }
    if resp.clicked() {
        acts.push(UiAction::TogglePause);
    }
}

/// Thin red scrubber pinned to the bottom of the mini-player stage (HTML
/// reference). Click seeks, drag scrubs.
fn mini_scrubber(
    ui: &mut Ui,
    stage: egui::Rect,
    status: &PlaybackStatus,
    seekable: bool,
    acts: &mut Vec<UiAction>,
) {
    let track_h = 3.0;
    let hit = egui::Rect::from_min_max(
        egui::pos2(stage.left(), stage.bottom() - 12.0),
        egui::pos2(stage.right(), stage.bottom()),
    );
    let resp = ui.interact(
        hit,
        egui::Id::unique("mini-scrubber"),
        Sense::click_and_drag(),
    );
    let fraction = if status.duration > 0.0 {
        (status.time_pos / status.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let accent = super::design::SEEKBAR_COLOR;
    let cy = stage.bottom() - track_h * 0.5 - 1.5;
    let p = ui.painter();
    p.line_segment(
        [egui::pos2(stage.left(), cy), egui::pos2(stage.right(), cy)],
        egui::Stroke::new(track_h, Color32::from_white_alpha(70)),
    );
    p.line_segment(
        [
            egui::pos2(stage.left(), cy),
            egui::pos2(stage.left() + fraction * stage.width(), cy),
        ],
        egui::Stroke::new(track_h, accent),
    );
    p.circle_filled(
        egui::pos2(stage.left() + fraction * stage.width(), cy),
        3.5,
        accent,
    );
    resp.widget_info(|| egui::WidgetInfo::slider(seekable, f64::from(fraction), "Seek"));
    if seekable {
        let target = |point: egui::Pos2| {
            ((point.x - stage.left()) / stage.width().max(1.0)).clamp(0.0, 1.0) as f64
                * status.duration
        };
        if let Some(point) = resp.interact_pointer_pos() {
            if resp.dragged() {
                acts.push(UiAction::ScrubSeek(target(point)));
            } else if resp.clicked() {
                acts.push(UiAction::Seek(target(point)));
            }
        }
        if let Some(point) = resp.hover_pos() {
            resp.on_hover_text(fmt_time(target(point)));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn feed_page(
    ui: &mut Ui,
    tab: BrowseTab,
    signed_in: bool,
    signing_in: bool,
    feed_note: Option<&str>,
    loading: bool,
    cards: &[VideoCard],
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    if tab.requires_auth() && !signed_in {
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.label(
                RichText::new(format!("Sign in with Google to view your {}.", tab.label()))
                    .size(15.0),
            );
            ui.add_space(8.0);
            if ui
                .add_enabled(!signing_in, egui::Button::new("Sign in with Google"))
                .clicked()
            {
                acts.push(UiAction::SignIn);
            }
        });
    } else {
        if let Some(note) = feed_note {
            ui.label(
                RichText::new(note)
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            );
        }
        if tab == BrowseTab::Home {
            if loading && cards.is_empty() {
                skeleton_home(ui);
            } else if cards.is_empty() {
                egui::Frame::NONE
                    .fill(ui.visuals().faint_bg_color)
                    .stroke(ui.visuals().window_stroke)
                    .corner_radius(egui::CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(20, 18))
                    .show(ui, |ui| {
                        ui.label(RichText::new("No videos to show").size(16.0).strong());
                        ui.add_space(3.0);
                        ui.weak("Check your filters or refresh this feed.");
                    });
            } else {
                // Fade the first real cards in over 180ms; instant under reduced motion.
                let a = super::design::timed_appear(
                    ui,
                    egui::Id::unique("feed-content-appear"),
                    CONTENT_FADE_SECS,
                );
                if a < 1.0 {
                    ui.set_opacity(a);
                }
                home_grid_scrolled(
                    ui,
                    "feed-grid",
                    cards,
                    card_ctx,
                    scroll_y,
                    pending_scroll_y,
                    Some(thumbs),
                    acts,
                );
                draw_card_action_menu(ui.ctx(), "home", card_ctx, acts);
            }
        } else if loading && cards.is_empty() {
            super::components::skeleton(ui);
        } else if cards.is_empty() {
            ui.heading("No videos to show");
            ui.weak("Check your filters or refresh this feed.");
        } else {
            // Fade the first real cards in after the skeleton (loading
            // placeholder transition); instant under reduced motion.
            let a = super::design::appear(ui, egui::Id::unique("feed-content-appear"));
            if a < 1.0 {
                ui.set_opacity(a);
            }
            video_grid_scrolled(
                ui,
                "feed-grid",
                cards,
                card_ctx,
                scroll_y,
                pending_scroll_y,
                Some(thumbs),
                acts,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn account_history_page(
    ui: &mut Ui,
    signed_in: bool,
    signing_in: bool,
    feed_note: Option<&str>,
    loading: bool,
    cards: &[VideoCard],
    topic_chips: &[crate::api::ChipOption],
    continuation: Option<&str>,
    in_flight: bool,
    pagination_failed: bool,
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    super::history::draw_account_history_page(
        ui,
        signed_in,
        signing_in,
        feed_note,
        loading,
        cards,
        topic_chips,
        continuation,
        in_flight,
        pagination_failed,
        card_ctx,
        scroll_y,
        pending_scroll_y,
        thumbs,
        acts,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn account_subscriptions_page(
    ui: &mut Ui,
    signed_in: bool,
    signing_in: bool,
    feed_note: Option<&str>,
    loading: bool,
    cards: &[VideoCard],
    topic_chips: &[crate::api::ChipOption],
    links: &[crate::api::DiscoveryLink],
    continuation: Option<&str>,
    in_flight: bool,
    pagination_failed: bool,
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    super::subscriptions::draw_account_subscriptions_page(
        ui,
        signed_in,
        signing_in,
        feed_note,
        loading,
        cards,
        topic_chips,
        links,
        continuation,
        in_flight,
        pagination_failed,
        card_ctx,
        scroll_y,
        pending_scroll_y,
        thumbs,
        acts,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn account_watch_later_page(
    ui: &mut Ui,
    signed_in: bool,
    signing_in: bool,
    feed_note: Option<&str>,
    loading: bool,
    cards: &[VideoCard],
    topic_chips: &[crate::api::ChipOption],
    links: &[crate::api::DiscoveryLink],
    continuation: Option<&str>,
    in_flight: bool,
    pagination_failed: bool,
    card_ctx: &CardViewCtx<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    super::collections::draw_account_watch_later_page(
        ui,
        signed_in,
        signing_in,
        feed_note,
        loading,
        cards,
        topic_chips,
        links,
        continuation,
        in_flight,
        pagination_failed,
        card_ctx,
        scroll_y,
        pending_scroll_y,
        thumbs,
        acts,
    );
}

pub struct SearchPageProps<'a> {
    pub query: &'a str,
    pub loading: bool,
    pub offline_note: Option<&'a str>,
    pub recent_searches: &'a [SearchHistoryItem],
    pub entries: &'a [SearchEntry],
    pub continuation: Option<&'a str>,
    pub in_flight: bool,
    pub pagination_failed: bool,
    pub card_ctx: &'a CardViewCtx<'a>,
}

/// Auto-fetch the next Search page within `420` logical pixels of the list bottom,
/// enforcing single in-flight request, per-token cooldown, and no auto-retry after failure.
#[allow(clippy::too_many_arguments)]
fn maybe_auto_load_search_more(
    ui: &egui::Ui,
    query: &str,
    continuation: Option<&str>,
    has_entries: bool,
    loading: bool,
    in_flight: bool,
    pagination_failed: bool,
    scroll: SearchScrollState,
    acts: &mut Vec<UiAction>,
) {
    let remaining = scroll.content_h - (scroll.offset_y + scroll.viewport_h);
    let auto_id = ui.make_persistent_id(("search-auto-load", query));
    if let Some(tok) = continuation {
        if pagination_failed {
            return;
        }
        let now = ui.input(|i| i.time);
        let prev = ui.ctx().data(|d| d.get_temp::<(String, f64)>(auto_id));
        let cooled_down = prev
            .as_ref()
            .is_none_or(|(last_tok, at)| last_tok != tok || (now - *at) >= 2.0);
        if !loading && !in_flight && has_entries && remaining <= 420.0 && cooled_down {
            ui.ctx()
                .data_mut(|d| d.insert_temp(auto_id, (tok.to_owned(), now)));
            acts.push(UiAction::LoadMoreBrowse);
        }
    } else {
        ui.ctx().data_mut(|d| d.remove::<(String, f64)>(auto_id));
    }
}

pub fn search_page(
    ui: &mut Ui,
    props: &SearchPageProps<'_>,
    scroll_y: &mut f32,
    pending_scroll_y: Option<f32>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    ui.label(
        RichText::new(format!("Search: {}", props.query))
            .size(20.0)
            .strong(),
    );
    if let Some(note) = props.offline_note {
        ui.add_space(4.0);
        let warn = ui.visuals().warn_fg_color;
        egui::Frame::NONE
            .fill(warn.gamma_multiply(0.10))
            .stroke(Stroke::new(1.0, warn.gamma_multiply(0.35)))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.label(RichText::new(note).size(12.5).color(warn));
            });
    }
    if !props.recent_searches.is_empty() {
        let q_low = props.query.to_ascii_lowercase();
        let chips: Vec<&SearchHistoryItem> = props
            .recent_searches
            .iter()
            .filter(|s| {
                s.query != props.query
                    && (q_low.is_empty() || s.query.to_ascii_lowercase().contains(&q_low))
            })
            .take(6)
            .collect();
        if !chips.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                ui.label(
                    RichText::new("Local recent:")
                        .size(11.5)
                        .color(ui.visuals().weak_text_color()),
                );
                for s in chips {
                    egui::Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .stroke(ui.visuals().window_stroke)
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(&s.query).size(12.0))
                                        .frame(false),
                                )
                                .clicked()
                            {
                                acts.push(UiAction::SubmitSearch(s.query.clone()));
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(tr!(library_x))
                                            .size(11.0)
                                            .color(ui.visuals().weak_text_color()),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text(tr!(library_remove_search_entry))
                                .clicked()
                            {
                                acts.push(UiAction::DeleteSearchEntry(s.query.clone()));
                            }
                        });
                }
            });
        }
    }
    ui.add_space(8.0);
    if props.loading && props.entries.is_empty() {
        skeleton_search(ui);
    } else if props.entries.is_empty() {
        egui::Frame::NONE
            .fill(ui.visuals().faint_bg_color)
            .stroke(ui.visuals().window_stroke)
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(20, 18))
            .show(ui, |ui| {
                ui.label(RichText::new("No matching results").size(16.0).strong());
                ui.add_space(3.0);
                ui.weak("Try another phrase or clear your filters.");
            });
    } else {
        // Fade the first results in over 180ms; instant under reduced motion.
        let a = super::design::timed_appear(
            ui,
            egui::Id::unique("search-content-appear"),
            CONTENT_FADE_SECS,
        );
        if a < 1.0 {
            ui.set_opacity(a);
        }
        let scroll = search_entries_scrolled(
            ui,
            "search-grid",
            props.entries,
            props.card_ctx,
            props.loading,
            props.pagination_failed,
            scroll_y,
            pending_scroll_y,
            Some(thumbs),
            acts,
        );
        maybe_auto_load_search_more(
            ui,
            props.query,
            props.continuation,
            !props.entries.is_empty(),
            props.loading,
            props.in_flight,
            props.pagination_failed,
            scroll,
            acts,
        );
        draw_card_action_menu(ui.ctx(), "search", props.card_ctx, acts);
        draw_search_link_menu(ui.ctx(), acts);
    }
}

fn build_watch_controls<'a>(props: &'a WatchPageProps<'a>) -> WatchControls<'a> {
    let has_hls = props
        .watch
        .is_some_and(|w| w.streams.hls_manifest_url.is_some());
    let captions = props.watch.map_or(&[][..], |w| &w.streams.captions);
    let translation_languages = props
        .watch
        .map_or(&[][..], |w| &w.streams.translation_languages);
    let chapters = props.watch.map_or(&[][..], |w| &w.details.chapters);
    WatchControls {
        status: props.status,
        is_live: props.watch.is_some_and(|w| w.streams.is_live),
        quality: props.quality,
        variants: props.video_variants,
        has_hls,
        audio_tracks: props.audio_tracks,
        selected_audio_lang: props.audio_lang,
        captions,
        translation_languages,
        selected_caption: props.caption_track,
        selected_tlang: props.caption_tlang,
        sub_font_scale: props.sub_font_scale,
        sub_bottom_margin: props.sub_bottom_margin,
        sub_bg_alpha: props.sub_bg_alpha,
        chapters,
        sponsor_segments: props.sponsor_segments,
        sponsor_skip: props.sponsor_skip,
        sb_categories: props.sb_categories,
        sb_channel_excluded: props.sb_channel_excluded,
        ryd_enabled: props.ryd_enabled,
        dearrow_enabled: props.dearrow_enabled,
        repeat_mode: props.repeat_mode,
        autoplay_policy: props.autoplay_policy,
        fullscreen: false,
        pip_open: props.pip_open,
        audio_only: props.audio_only,
        volume: props.volume,
        speed: props.speed,
        loudnorm: props.loudnorm,
        tone_mapping: props.tone_mapping,
        safe_mode: props.safe_mode,
        interpolation: props.interpolation,
        audio_devices: props.audio_devices,
        selected_audio_device: props.selected_audio_device,
        show_stats: props.show_stats,
        buffer_profile: props.buffer_profile,
        power_mode: props.power_mode,
    }
}

pub fn fullscreen_watch_page(
    ui: &mut Ui,
    props: &WatchPageProps<'_>,
    video_size_px: &mut [i32; 2],
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let mut ctrl = build_watch_controls(props);
    ctrl.fullscreen = true;
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::BLACK))
        .show(ui, |ui| {
            let stage = ui.available_size();
            let bar_h = if stage.x < 760.0 { 112.0 } else { 78.0 };
            let prev_alpha = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(egui::Id::unique("watch-overlay-alpha")))
                .unwrap_or(1.0);
            let vid = props
                .active_video_id
                .or_else(|| props.watch.map(|w| w.streams.video_id.as_str()));
            video_viewport(
                ui,
                props.tex_id,
                stage,
                props.status.width,
                props.status.height,
                props.caption_cues,
                props.status.time_pos,
                props.sub_font_scale,
                if prev_alpha > 0.01 {
                    props.sub_bottom_margin.max(bar_h + 8.0)
                } else {
                    props.sub_bottom_margin
                },
                props.sub_bg_alpha,
                video_size_px,
                props.volume,
                props.scroll_wheel_volume,
                props.status.paused,
                props.status.muted,
                props.pip_open,
                props.audio_only,
                props.always_on_top,
                props.status.phase,
                vid,
                props.fx.as_ref(),
                Some(thumbs),
                acts,
            );
            let stage_rect = ui
                .ctx()
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("last-watch-stage-rect")))
                .unwrap_or_else(|| ui.available_rect_before_wrap());
            let controls_alpha = props.fx.as_ref().map_or(1.0, |f| f.controls_alpha);
            watch_overlay_controls(ui, stage_rect, &ctrl, controls_alpha, acts);
        });
}

/// FP4.4.1 (missing-audio report during auto downgrading): the red audio-loss
/// indication must not fire while a same-video reload is in flight. Since FP4.3/FP4.4
/// a quality switch or recovery reload RETAINS the observed timeline
/// (`duration`/`time_pos` keep the pre-reload values), while `aid` is 0 until the
/// replacement file initializes its audio track (libmpv resets track selection on
/// `loadfile replace` and selects the external `audio-files` track at playback
/// init). The old `duration > 0 && time_pos > 2 && aid <= 0` gate — designed for
/// fresh playback where the timeline resets to 0 — therefore reported "NO AUDIO"
/// through the whole reload window; on a slow connection that window is long, so
/// Stats for Nerds showed a persistent false `NO AUDIO (aid=0)` while the video
/// stayed in the loading state (the reported symptom). The audio is merely not
/// yet initialized there. Only a settled phase with no selected audio track is a
/// genuine audio loss, so the indication stays available for legitimately silent
/// videos once playback is actually running.
pub fn audio_loss_indicated(status: &PlaybackStatus) -> bool {
    status.duration > 0.0
        && status.time_pos > 2.0
        && status.aid <= 0
        && !matches!(
            status.phase,
            PlaybackPhase::Loading | PlaybackPhase::SwitchingQuality | PlaybackPhase::Recovering
        )
}

fn paint_telemetry_line(ui: &mut Ui, props: &WatchPageProps<'_>) {
    let status = props.status;
    if !props.show_stats {
        if status.buffering {
            ui.weak("Buffering...");
        }
        if audio_loss_indicated(status) {
            ui.colored_label(ui.visuals().error_fg_color, "No audio track is playing");
        }
        for text in [props.sponsor_note, props.status_note]
            .into_iter()
            .flatten()
        {
            ui.label(text);
        }
        return;
    }
    let active_hw = if status.hwdec_current.is_empty() {
        "none"
    } else {
        &status.hwdec_current
    };
    let ao_txt = if status.ao.is_empty() {
        "none"
    } else {
        &status.ao
    };
    let ac_txt = if status.audio_codec.is_empty() {
        "none"
    } else {
        &status.audio_codec
    };
    let audio_txt = if audio_loss_indicated(status) {
        format!("ao:{ao_txt} NO AUDIO (aid={})", status.aid)
    } else {
        format!("ao:{ao_txt} {ac_txt}")
    };
    let buf = if status.buffering { " | BUFFERING" } else { "" };
    let sb_txt = props
        .sponsor_note
        .map_or_else(String::new, |s| format!(" | {s}"));
    let note_txt = props
        .status_note
        .map_or_else(String::new, |s| format!(" | {s}"));
    ui.label(
        RichText::new(format!(
            "[{}] {} | {}x{} @ {:.0}/{:.0}fps | hw:{active_hw} | {audio_txt} | cache:{:.1}s ({:.0}kbps) | drops:{}/{}{}{}{}",
            status.phase.label(),
            if status.video_codec.is_empty() {
                props.stream_summary
            } else {
                &status.video_codec
            },
            status.width,
            status.height,
            props.render_fps,
            status.fps,
            status.cache_secs,
            status.cache_kbps,
            status.drop_frames,
            status.decoder_drops,
            buf,
            sb_txt,
            note_txt,
        ))
        .size(11.5)
        .color(if audio_txt.contains("NO AUDIO") {
            ui.visuals().error_fg_color
        } else {
            ui.visuals().weak_text_color()
        }),
    );

    if props.show_stats {
        let gpu_txt = props
            .gpu_gl_ms
            .map_or_else(|| "N/A".to_owned(), |g| format!("{g:.2} ms"));
        let dr_txt = match props.dynamic_range {
            DynamicRange::Sdr => "SDR",
            DynamicRange::Hdr10 => "HDR10 (tone-mapped to 8-bit SDR FBO)",
            DynamicRange::Hlg => "HLG (tone-mapped to 8-bit SDR FBO)",
        };
        let vid = props.watch.map_or("-", |w| w.streams.video_id.as_str());
        let prim = if status.primaries.is_empty() {
            "-"
        } else {
            &status.primaries
        };
        let gamma = if status.gamma.is_empty() {
            "-"
        } else {
            &status.gamma
        };
        let colormx = if status.colormatrix.is_empty() {
            "-"
        } else {
            &status.colormatrix
        };
        let pix = if status.pixel_format.is_empty() {
            "-"
        } else {
            &status.pixel_format
        };
        egui::Frame::NONE
            .fill(ui.visuals().window_fill)
            .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.label(RichText::new("Stats for Nerds").size(12.5).strong());
                ui.label(
                    RichText::new(format!(
                        "Video ID: {vid}  |  State: {}  |  Speed: {:.2}x  |  Vol: {:.0}%{}",
                        status.phase.label(),
                        props.speed,
                        props.volume,
                        if props.loudnorm { " (LUFS norm)" } else { "" },
                    ))
                    .size(11.5),
                );
                ui.label(
                    RichText::new(format!(
                        "Stream: {} ({:.0} kbps v / {:.0} kbps a)  |  {}x{} @ {:.1}fps ({}x{:.1} ui/ren)  |  PixFmt: {pix}",
                        props.stream_summary,
                        props.video_bitrate as f64 / 1000.0,
                        props.audio_bitrate as f64 / 1000.0,
                        status.width,
                        status.height,
                        status.fps,
                        props.ui_fps.round(),
                        props.render_fps,
                    ))
                    .size(11.5),
                );
                ui.label(
                    RichText::new(format!(
                        "Color / HDR: {dr_txt} ({}-bit)  |  primaries={prim} gamma={gamma} matrix={colormx} levels={} peak={:.2}  |  Map: {}",
                        props.bit_depth.max(8),
                        if status.colorlevels.is_empty() { "-" } else { &status.colorlevels },
                        status.sig_peak,
                        props.tone_mapping.label(),
                    ))
                    .size(11.5),
                );
                ui.label(
                    RichText::new(format!(
                        "Decode: hw={active_hw} (fallbacks={})  |  AO={ao_txt} ({ac_txt})  |  A/V Sync: {:+.2} ms  |  Drops: {}/{}",
                        status.hwdec_fallbacks,
                        status.avsync_ms,
                        status.drop_frames,
                        status.decoder_drops,
                    ))
                    .size(11.5),
                );
                let net = props.net;
                let mib = 1024.0 * 1024.0;
                let media_kbps = props.video_bitrate.saturating_add(props.audio_bitrate) as f64 / 1000.0;
                let abr_txt = props.abr_note.unwrap_or(if props.quality == QualityMode::Auto {
                    "Auto (monitoring)"
                } else {
                    "Locked"
                });
                ui.label(
                    RichText::new(format!(
                        "Net Est: {:.0} kbps (RTT {:.0} ms)  |  Media Bitrate: {:.0} kbps  |  Profile: {} / {}  |  ABR: {abr_txt}",
                        net.est_bps / 1000.0,
                        net.rtt_ms,
                        media_kbps,
                        net.profile.label(),
                        props.power_mode.label(),
                    ))
                    .size(11.5),
                );
                ui.label(
                    RichText::new(format!(
                        "Buffers: V {:.1} + A {:.1} / {:.0} MiB HTTP  |  mpv Cache: {:.2}s ({} ranges)  |  DL: {} act / {} pend  |  Chunks: V {} / A {} KiB",
                        net.video_buf_bytes as f64 / mib,
                        net.audio_buf_bytes as f64 / mib,
                        net.http_budget_bytes as f64 / mib,
                        status.cache_secs,
                        status.buffered_ranges.len(),
                        net.active_downloads,
                        net.pending_requests,
                        net.last_video_chunk_bytes / 1024,
                        net.last_audio_chunk_bytes / 1024,
                    ))
                    .size(11.5),
                );
                ui.label(
                    RichText::new(format!(
                        "Cache Hit/Miss: {}/{}  |  DL/Cons/Disc: {:.2}/{:.2}/{:.2} MiB  |  Retries: {}  |  Refreshes: {}  |  Rebuffers: {} ({:.1}s)  |  Rec: {}/3  |  GL: {:.2}ms/{gpu_txt}",
                        net.cache_hits,
                        net.cache_misses,
                        net.downloaded_bytes as f64 / mib,
                        net.consumed_bytes as f64 / mib,
                        net.discarded_bytes as f64 / mib,
                        net.retry_count,
                        net.url_refresh_count,
                        net.rebuffer_count,
                        net.rebuffer_ms as f64 / 1000.0,
                        props.recovery_attempts,
                        props.cpu_gl_ms,
                    ))
                    .size(11.5),
                );
            });
    }
}

fn related_pager(
    ui: &mut Ui,
    details: &crate::api::WatchDetails,
    loading: bool,
    acts: &mut Vec<UiAction>,
) {
    if details.related_token.is_some()
        && ui
            .add_enabled(!loading, egui::Button::new(tr!(phase6_more_related)))
            .clicked()
    {
        acts.push(UiAction::LoadMoreRelated);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WatchMetaPop {
    Share,
    Save,
    More,
}

#[derive(Clone, Copy)]
struct WatchMetaPopState {
    open: WatchMetaPop,
    opened_at: f64,
}

fn watch_meta_pop_id() -> egui::Id {
    egui::Id::unique("watch-meta-popover-state")
}

fn watch_action_btn(
    ui: &mut Ui,
    label: &str,
    pressed: bool,
    min_w: f32,
    corner: egui::CornerRadius,
) -> egui::Response {
    let font = egui::FontId::proportional(12.5);
    let text_col = if pressed {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().text_color()
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_col);
    let w = (galley.size().x + 24.0).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 37.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov = super::design::timed_bool(
        ui,
        resp.id.with("hov"),
        resp.hovered() || resp.has_focus(),
        0.14,
    );
    let base_fill = if pressed {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().faint_bg_color
    };
    let hover_fill = if pressed {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().widgets.hovered.bg_fill
    };
    let fill = egui::Color32::from_rgba_unmultiplied(
        (base_fill.r() as f32 + (hover_fill.r() as f32 - base_fill.r() as f32) * hov) as u8,
        (base_fill.g() as f32 + (hover_fill.g() as f32 - base_fill.g() as f32) * hov) as u8,
        (base_fill.b() as f32 + (hover_fill.b() as f32 - base_fill.b() as f32) * hov) as u8,
        (base_fill.a() as f32 + (hover_fill.a() as f32 - base_fill.a() as f32) * hov) as u8,
    );
    let stroke = if resp.has_focus() || pressed {
        ui.visuals().selection.stroke
    } else if hov > 0.05 {
        Stroke::new(1.0, ui.visuals().widgets.hovered.bg_stroke.color)
    } else {
        Stroke::new(1.0, ui.visuals().window_stroke.color)
    };
    ui.painter()
        .rect(rect, corner, fill, stroke, egui::StrokeKind::Inside);
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_col,
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, pressed, label));
    resp
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WatchActionIcon {
    ThumbUp,
    ThumbDown,
    Share,
    Bookmark,
}

fn paint_watch_action_icon(
    p: &egui::Painter,
    center: egui::Pos2,
    icon: WatchActionIcon,
    filled: bool,
    color: Color32,
) {
    let origin = center - vec2(9.0, 9.0);
    let stroke = Stroke::new(1.45, color);
    let stroke_closed = |pts: &[(f32, f32)]| {
        for seg in pts.windows(2) {
            p.line_segment(
                [
                    origin + vec2(seg[0].0, seg[0].1),
                    origin + vec2(seg[1].0, seg[1].1),
                ],
                stroke,
            );
        }
    };
    let thumb = |up: bool| {
        let pt = |(x, y): (f32, f32)| {
            let yy = if up { y } else { 18.0 - y };
            origin + vec2(x, yy)
        };
        let cuff = egui::Rect::from_two_pos(pt((2.2, 8.2)), pt((5.0, 15.2)));
        if filled {
            p.rect_filled(cuff, 1.0, color);
            let palm = vec![
                pt((5.9, 7.4)),
                pt((14.5, 7.4)),
                pt((15.5, 8.4)),
                pt((14.3, 14.4)),
                pt((13.2, 15.2)),
                pt((5.9, 15.2)),
            ];
            let tip = vec![
                pt((5.9, 8.1)),
                pt((8.9, 2.4)),
                pt((10.6, 2.6)),
                pt((10.4, 7.8)),
            ];
            p.add(egui::Shape::convex_polygon(palm, color, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(tip, color, Stroke::NONE));
        } else {
            p.rect_stroke(cuff, 1.0, stroke, egui::StrokeKind::Middle);
            let outline = [
                (5.8, 8.2),
                (8.9, 2.5),
                (10.5, 2.7),
                (10.3, 7.2),
                (14.4, 7.2),
                (15.4, 8.2),
                (14.2, 14.3),
                (13.2, 15.2),
                (5.8, 15.2),
                (5.8, 8.2),
            ];
            for seg in outline.windows(2) {
                p.line_segment([pt(seg[0]), pt(seg[1])], stroke);
            }
        }
    };
    match icon {
        WatchActionIcon::ThumbUp => thumb(true),
        WatchActionIcon::ThumbDown => thumb(false),
        WatchActionIcon::Share => {
            stroke_closed(&[
                (10.4, 3.2),
                (15.8, 8.5),
                (10.4, 13.8),
                (10.4, 10.6),
                (7.0, 10.6),
                (4.6, 11.7),
                (2.7, 14.0),
                (3.4, 10.6),
                (5.2, 7.9),
                (7.8, 6.5),
                (10.4, 6.2),
                (10.4, 3.2),
            ]);
        }
        WatchActionIcon::Bookmark => {
            if filled {
                let left = vec![
                    origin + vec2(4.6, 2.6),
                    origin + vec2(9.1, 2.6),
                    origin + vec2(9.1, 12.2),
                    origin + vec2(4.6, 15.4),
                ];
                let right = vec![
                    origin + vec2(8.9, 2.6),
                    origin + vec2(13.4, 2.6),
                    origin + vec2(13.4, 15.4),
                    origin + vec2(8.9, 12.2),
                ];
                p.add(egui::Shape::convex_polygon(left, color, Stroke::NONE));
                p.add(egui::Shape::convex_polygon(right, color, Stroke::NONE));
            } else {
                stroke_closed(&[
                    (4.6, 2.6),
                    (13.4, 2.6),
                    (13.4, 15.4),
                    (9.0, 12.1),
                    (4.6, 15.4),
                    (4.6, 2.6),
                ]);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn watch_icon_action_btn(
    ui: &mut Ui,
    icon: WatchActionIcon,
    filled: bool,
    count: Option<&str>,
    a11y_label: &str,
    pressed: bool,
    min_w: f32,
    corner: egui::CornerRadius,
) -> egui::Response {
    let icon_col = if pressed {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().text_color()
    };
    let galley = count.filter(|s| !s.is_empty()).map(|s| {
        ui.painter()
            .layout_no_wrap(s.to_owned(), egui::FontId::proportional(12.5), icon_col)
    });
    let inner_w = match &galley {
        Some(g) => 18.0 + 5.0 + g.size().x,
        None => 18.0,
    };
    let pad_x = if galley.is_some() { 20.0 } else { 14.0 };
    let w = (inner_w + pad_x).max(min_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 37.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov = super::design::timed_bool(
        ui,
        resp.id.with("hov"),
        resp.hovered() || resp.has_focus(),
        0.14,
    );
    let base_fill = if pressed {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().faint_bg_color
    };
    let hover_fill = if pressed {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().widgets.hovered.bg_fill
    };
    let fill = egui::Color32::from_rgba_unmultiplied(
        (base_fill.r() as f32 + (hover_fill.r() as f32 - base_fill.r() as f32) * hov) as u8,
        (base_fill.g() as f32 + (hover_fill.g() as f32 - base_fill.g() as f32) * hov) as u8,
        (base_fill.b() as f32 + (hover_fill.b() as f32 - base_fill.b() as f32) * hov) as u8,
        (base_fill.a() as f32 + (hover_fill.a() as f32 - base_fill.a() as f32) * hov) as u8,
    );
    let stroke = if resp.has_focus() || pressed {
        ui.visuals().selection.stroke
    } else if hov > 0.05 {
        Stroke::new(1.0, ui.visuals().widgets.hovered.bg_stroke.color)
    } else {
        Stroke::new(1.0, ui.visuals().window_stroke.color)
    };
    let p = ui.painter();
    p.rect(rect, corner, fill, stroke, egui::StrokeKind::Inside);
    let start_x = rect.center().x - inner_w * 0.5;
    paint_watch_action_icon(
        p,
        egui::pos2(start_x + 9.0, rect.center().y),
        icon,
        filled,
        icon_col,
    );
    if let Some(g) = galley {
        p.galley(
            egui::pos2(start_x + 23.0, rect.center().y - g.size().y * 0.5),
            g,
            icon_col,
        );
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, pressed || filled, a11y_label)
    });
    resp
}

fn watch_subscribe_btn(ui: &mut Ui, subscribed: bool, label: &str) -> egui::Response {
    let font = egui::FontId::proportional(12.5);
    let (base_fill, hover_fill, text_col, border) = if subscribed {
        (
            ui.visuals().faint_bg_color,
            ui.visuals().widgets.hovered.bg_fill,
            ui.visuals().text_color(),
            Stroke::new(1.0, ui.visuals().window_stroke.color),
        )
    } else {
        let fg = ui.visuals().strong_text_color();
        let bg = ui.visuals().panel_fill;
        (fg, fg.gamma_multiply(0.88), bg, Stroke::NONE)
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, text_col);
    let (rect, resp) = ui.allocate_exact_size(
        vec2((galley.size().x + 28.0).max(100.0), 37.0),
        Sense::click(),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov = super::design::timed_bool(
        ui,
        resp.id.with("sub-hov"),
        resp.hovered() || resp.has_focus(),
        0.14,
    );
    let fill = if hov > 0.5 { hover_fill } else { base_fill };
    let stroke = if resp.has_focus() {
        ui.visuals().selection.stroke
    } else {
        border
    };
    ui.painter().rect(
        rect,
        egui::CornerRadius::same(9),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_col,
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, subscribed, label));
    resp
}

pub(super) fn watch_pop_section(ui: &mut Ui, title: &str) {
    egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: 10,
            right: 10,
            top: 7,
            bottom: 3,
        })
        .show(ui, |ui| {
            ui.label(
                RichText::new(title)
                    .size(10.5)
                    .strong()
                    .color(ui.visuals().weak_text_color()),
            );
        });
}

pub(super) fn watch_pop_divider(ui: &mut Ui) {
    let r = ui
        .allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover())
        .0;
    ui.painter().line_segment(
        [
            egui::pos2(r.left() + 8.0, r.center().y),
            egui::pos2(r.right() - 8.0, r.center().y),
        ],
        Stroke::new(1.0, ui.visuals().window_stroke.color),
    );
}

pub(super) fn watch_pop_item(ui: &mut Ui, label: &str, checked: bool) -> bool {
    let w = (ui.available_width() - 4.0).max(150.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(6),
            ui.visuals().widgets.hovered.bg_fill,
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        ui.visuals().text_color(),
    );
    if checked {
        ui.painter().text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "✓",
            egui::FontId::proportional(12.5),
            ui.visuals().hyperlink_color,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, checked, label));
    resp.clicked()
}

/// FP4.6C: non-interactive status row for the account popup menus — states the
/// verified Google-account subscription (Subscribed / Not subscribed / Unknown)
/// without looking like a clickable action.
pub(super) fn watch_pop_status(ui: &mut Ui, label: &str, positive: bool) {
    let w = (ui.available_width() - 4.0).max(150.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    let color = if positive {
        egui::Color32::from_rgb(138, 210, 158)
    } else {
        ui.visuals().weak_text_color()
    };
    ui.painter().text(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(11.5),
        color,
    );
}

fn toggle_watch_meta_pop(ctx: &egui::Context, pop: WatchMetaPop, now: f64) {
    ctx.data_mut(|d| {
        let cur = d.get_temp::<WatchMetaPopState>(watch_meta_pop_id());
        if cur.is_some_and(|s| s.open == pop) {
            d.remove::<WatchMetaPopState>(watch_meta_pop_id());
        } else {
            d.insert_temp(
                watch_meta_pop_id(),
                WatchMetaPopState {
                    open: pop,
                    opened_at: now,
                },
            );
        }
    });
}

fn draw_watch_meta_popover(
    ctx: &egui::Context,
    anchor: egui::Rect,
    state: WatchMetaPopState,
    now: f64,
    content: impl FnOnce(&mut Ui, &mut bool),
) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.data_mut(|d| d.remove::<WatchMetaPopState>(watch_meta_pop_id()));
        return;
    }
    let reduced = ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        let elapsed = (now - state.opened_at).max(0.0);
        if elapsed < 0.15 {
            ctx.request_repaint();
            super::design::ease_out_cubic((elapsed / 0.15) as f32)
        } else {
            1.0
        }
    };
    let screen = ctx.content_rect();
    let pop_w = 250.0_f32.min((screen.width() - 24.0).max(190.0));
    let pos_x = (anchor.right() - pop_w)
        .max(screen.left() + 8.0)
        .min((screen.right() - pop_w - 8.0).max(screen.left() + 8.0));
    let pos_y = (anchor.bottom() + 6.0).min((screen.bottom() - 200.0).max(screen.top() + 8.0))
        + (1.0 - enter_t) * 6.0;
    let mut close_now = false;
    let mut popup_rect = egui::Rect::NOTHING;
    let visuals = ctx.global_style().visuals.clone();
    egui::Area::new(egui::Id::unique("watch-meta-popover-area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(egui::pos2(pos_x, pos_y))
        .show(ctx, |ui| {
            ui.set_width(pop_w);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame = egui::Frame::NONE
                .fill(visuals.window_fill.gamma_multiply(0.97))
                .stroke(Stroke::new(1.0, visuals.window_stroke.color))
                .corner_radius(egui::CornerRadius::same(11))
                .shadow(egui::Shadow {
                    offset: [0, 10],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha(120),
                })
                .inner_margin(egui::Margin::symmetric(5, 5))
                .show(ui, |ui| {
                    ui.set_width(pop_w - 10.0);
                    content(ui, &mut close_now);
                });
            popup_rect = frame.response.rect;
        });
    let outside = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .press_origin()
                .is_some_and(|p| !popup_rect.contains(p) && !anchor.contains(p))
    });
    if close_now || outside {
        ctx.data_mut(|d| d.remove::<WatchMetaPopState>(watch_meta_pop_id()));
    }
}

/// Locks the Watch-page video stage height to the video's aspect ratio (16:9
/// until dimensions are known), capped at `max_h` so resizing or theater mode
/// never adds top/bottom black bars while preserving the video's ratio.
pub(super) fn watch_stage_height(avail_w: f32, max_h: f32, video_w: i64, video_h: i64) -> f32 {
    let aspect = if video_w > 0 && video_h > 0 {
        video_w as f32 / video_h as f32
    } else {
        16.0 / 9.0
    };
    (avail_w / aspect).min(max_h).max(1.0)
}

#[allow(clippy::too_many_arguments)]
pub fn watch_page(
    ui: &mut Ui,
    props: &WatchPageProps<'_>,
    visible_related: &[VideoCard],
    card_ctx: &CardViewCtx<'_>,
    show_full_desc: &mut bool,
    comment_heights: &mut Vec<(f32, f32)>,
    video_size_px: &mut [i32; 2],
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let full = ui.available_rect_before_wrap();
    let theater_id = egui::Id::unique("theater");
    let theater = ui
        .data(|d| d.get_temp::<bool>(theater_id))
        .unwrap_or_default();
    // Theater transition: animate the player height and the related-rail
    // geometry over the shared motion duration instead of jumping layouts.
    let theater_t = super::design::motion(ui, theater_id.with("theater-anim"), theater);
    let rail_factor = 1.0 - theater_t; // 1.0 = rail fully visible
    let wide_geom = full.width() >= super::design::WATCH_BREAKPOINT && rail_factor > 0.01;
    let wide = wide_geom && rail_factor > 0.5; // content columns at settled state
    let gap = if full.width() >= 1190.0 { 24.0 } else { 15.0 };
    let right_w = if full.width() >= 1190.0 { 348.0 } else { 286.0 };

    let mut right_rect = None;
    let main_rect = if wide_geom {
        let rail_w = right_w * rail_factor + gap * rail_factor;
        let left_w = (full.width() - rail_w).max(320.0);
        let left = egui::Rect::from_min_size(full.min, vec2(left_w, full.height()));
        let right = egui::Rect::from_min_max(
            egui::pos2(left.max.x + gap * rail_factor, full.min.y),
            full.max,
        );
        ui.painter().vline(
            left.max.x + gap * 0.5,
            full.y_range(),
            Stroke::new(1.0, ui.visuals().window_stroke.color),
        );
        right_rect = Some((right, rail_factor));
        left
    } else {
        full
    };

    let mut main_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(main_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    main_ui.set_clip_rect(main_rect);

    let now = ui.input(|i| i.time);
    let mut pop_anchors: [Option<egui::Rect>; 3] = [None, None, None];

    egui::ScrollArea::vertical()
        .id_salt("watch-main-scroll")
        .show(&mut main_ui, |ui| {
            let avail_w = (ui.available_width() - 8.0).max(320.0);
            let max_h = (ui.ctx().content_rect().height() - 210.0).clamp(320.0, 760.0);
            let (aspect_w, aspect_h) = if props.tex_id.is_some()
                && (props.status.width <= 0 || props.status.height <= 0)
                && let Some((rw, rh)) = props.fx.as_ref().and_then(|f| f.retained_size)
            {
                (rw, rh)
            } else {
                (props.status.width, props.status.height)
            };
            let player_h = watch_stage_height(avail_w, max_h, aspect_w, aspect_h);
            let bar_h = if avail_w < 760.0 { 112.0 } else { 78.0 };
            let prev_alpha = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(egui::Id::unique("watch-overlay-alpha")))
                .unwrap_or(1.0);
            let vid = props
                .active_video_id
                .or_else(|| props.watch.map(|w| w.streams.video_id.as_str()));
            video_viewport(
                ui,
                props.tex_id,
                vec2(avail_w, player_h),
                props.status.width,
                props.status.height,
                props.caption_cues,
                props.status.time_pos,
                props.sub_font_scale,
                if prev_alpha > 0.01 {
                    props.sub_bottom_margin.max(bar_h + 8.0)
                } else {
                    props.sub_bottom_margin
                },
                props.sub_bg_alpha,
                video_size_px,
                props.volume,
                props.scroll_wheel_volume,
                props.status.paused,
                props.status.muted,
                props.pip_open,
                props.audio_only,
                props.always_on_top,
                props.status.phase,
                vid,
                props.fx.as_ref(),
                Some(thumbs),
                acts,
            );
            let controls_alpha = props.fx.as_ref().map_or(1.0, |f| f.controls_alpha);
            let ctrl = build_watch_controls(props);
            if let Some(stage_rect) = ui
                .ctx()
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("last-watch-stage-rect")))
            {
                watch_overlay_controls(ui, stage_rect, &ctrl, controls_alpha, acts);
            }
            ui.add_space(6.0);

            if controls_alpha < 1.0 {
                ui.multiply_opacity(controls_alpha);
            }

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui.selectable_label(theater, "Theater").clicked() {
                    ui.data_mut(|d| d.insert_temp(theater_id, !theater));
                }
                if ui.button("Open queue").clicked() {
                    acts.push(UiAction::OpenQueue);
                }
                if let Some(w) = props.watch
                    && let Some(ch) = w
                        .details
                        .chapters
                        .iter()
                        .rev()
                        .find(|c| c.secs <= props.status.time_pos)
                {
                    ui.weak(&ch.title);
                }
            });
            paint_telemetry_line(ui, props);

            if let Some(note) = props.offline_notice {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(note)
                        .size(12.5)
                        .color(ui.visuals().warn_fg_color),
                );
            }
            if props.loading_watch && props.watch.is_none() {
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Loading video details...")
                        .color(ui.visuals().weak_text_color()),
                );
            } else if let Some(w) = props.watch {
                let d = &w.details;
                ui.add_space(14.0);
                let dearrow_title = props
                    .dearrow_info
                    .and_then(|da| da.title.as_deref())
                    .filter(|_| props.dearrow_enabled && !props.dearrow_show_original);
                let title_sz = (avail_w * 0.026).clamp(20.0, 25.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(dearrow_title.unwrap_or(&d.title))
                                .size(title_sz)
                                .strong()
                                .color(ui.visuals().text_color()),
                        )
                        .wrap(),
                    );
                    if dearrow_title.is_some() {
                        if ui
                            .small_button("[DeArrow — Show Original]")
                            .on_hover_text(format!("Original YouTube title: {}", d.title))
                            .clicked()
                        {
                            acts.push(UiAction::ToggleDeArrowOriginal);
                        }
                    } else if props.dearrow_show_original
                        && props
                            .dearrow_info
                            .and_then(|da| da.title.as_deref())
                            .is_some()
                        && ui.small_button("[Show DeArrow Title]").clicked()
                    {
                        acts.push(UiAction::ToggleDeArrowOriginal);
                    }
                });
                if !d.hashtags.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for tag in &d.hashtags {
                            if ui
                                .link(
                                    RichText::new(tag)
                                        .size(12.0)
                                        .color(ui.visuals().hyperlink_color),
                                )
                                .clicked()
                            {
                                acts.push(UiAction::SubmitSearch(tag.clone()));
                            }
                        }
                    });
                }

                // Channel row + right-aligned engagement action cluster (wraps cleanly on narrow widths).
                ui.add_space(12.0);
                let active_pop = ui
                    .ctx()
                    .data(|d| d.get_temp::<WatchMetaPopState>(watch_meta_pop_id()))
                    .map(|s| s.open);
                let mut channel_group = |ui: &mut Ui, acts: &mut Vec<UiAction>| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 11.0;
                        let (av_r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                        if !d.channel_avatar.is_empty() {
                            thumbs.paint(ui, av_r, &d.channel_avatar, 20.0);
                        } else {
                            super::design::paint_initials_avatar(ui, av_r, &d.channel);
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let ch_target = if crate::api::is_channel_id(&d.channel_id) {
                                    Some(crate::api::RemoteTarget::Channel(d.channel_id.clone()))
                                } else if d.channel_handle.starts_with('@') {
                                    Some(crate::api::RemoteTarget::Channel(
                                        d.channel_handle.clone(),
                                    ))
                                } else {
                                    None
                                };
                                let name_txt = RichText::new(&d.channel).size(14.0).strong();
                                if let Some(target) = ch_target {
                                    if ui.link(name_txt).clicked() {
                                        acts.push(UiAction::OpenRemote(target));
                                    }
                                } else {
                                    ui.label(name_txt);
                                }
                                if d.channel_verified {
                                    ui.label(
                                        RichText::new("✓")
                                            .size(11.5)
                                            .color(ui.visuals().hyperlink_color),
                                    )
                                    .on_hover_text("Verified channel");
                                }
                            });
                            if !d.subscribers.is_empty() {
                                ui.label(
                                    RichText::new(&d.subscribers)
                                        .size(12.0)
                                        .color(ui.visuals().weak_text_color()),
                                );
                            }
                        });
                        if !d.channel_id.is_empty() {
                            let sub_lbl = if props.library_flags.subscribed_channel {
                                tr!(library_subscribed_local)
                            } else {
                                tr!(library_subscribe_local)
                            };
                            if watch_subscribe_btn(
                                ui,
                                props.library_flags.subscribed_channel,
                                sub_lbl,
                            )
                            .on_hover_text("Local library subscription")
                            .clicked()
                            {
                                acts.push(UiAction::ToggleSubscribeCurrent);
                            }
                        }
                    });
                };
                let draw_like_dislike = |ui: &mut Ui, rtl: bool, acts: &mut Vec<UiAction>| {
                    let ryd_cnt = props
                        .ryd_votes
                        .filter(|_| props.ryd_enabled)
                        .map(|r| r.dislikes);
                    if props.signed_in {
                        let draw_like = |ui: &mut Ui, acts: &mut Vec<UiAction>| {
                            let liked = props.account_liked == Some(true);
                            let like_cnt = (!d.likes.is_empty()).then_some(d.likes.as_str());
                            let a11y = if liked { "Liked" } else { "Like" };
                            if watch_icon_action_btn(
                                ui,
                                WatchActionIcon::ThumbUp,
                                liked,
                                like_cnt,
                                a11y,
                                liked,
                                37.0,
                                egui::CornerRadius {
                                    nw: 9,
                                    sw: 9,
                                    ne: 0,
                                    se: 0,
                                },
                            )
                            .on_hover_text("Like on YouTube (Google Account)")
                            .clicked()
                            {
                                let act = if liked {
                                    AccountActionKind::RemoveLike
                                } else {
                                    AccountActionKind::Like
                                };
                                acts.push(UiAction::AccountPerform(act));
                            }
                        };
                        let draw_dislike = |ui: &mut Ui, acts: &mut Vec<UiAction>| {
                            let disliked = props.account_liked == Some(false);
                            let dislike_str = ryd_cnt.map(|cnt| cnt.to_string());
                            let a11y = if disliked { "Disliked" } else { "Dislike" };
                            if watch_icon_action_btn(
                                ui,
                                WatchActionIcon::ThumbDown,
                                disliked,
                                dislike_str.as_deref(),
                                a11y,
                                disliked,
                                37.0,
                                egui::CornerRadius {
                                    nw: 0,
                                    sw: 0,
                                    ne: 9,
                                    se: 9,
                                },
                            )
                            .on_hover_text("Dislike on YouTube (Google Account)")
                            .clicked()
                            {
                                let act = if disliked {
                                    AccountActionKind::RemoveLike
                                } else {
                                    AccountActionKind::Dislike
                                };
                                acts.push(UiAction::AccountPerform(act));
                            }
                        };
                        ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            if rtl {
                                draw_dislike(ui, acts);
                                draw_like(ui, acts);
                            } else {
                                draw_like(ui, acts);
                                draw_dislike(ui, acts);
                            }
                        });
                    } else if !d.likes.is_empty() || ryd_cnt.is_some() {
                        egui::Frame::NONE
                            .fill(ui.visuals().faint_bg_color)
                            .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                            .corner_radius(egui::CornerRadius::same(9))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if !d.likes.is_empty() {
                                        let col = ui.visuals().text_color();
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(18.0, 18.0),
                                            Sense::hover(),
                                        );
                                        paint_watch_action_icon(
                                            ui.painter(),
                                            r.center(),
                                            WatchActionIcon::ThumbUp,
                                            false,
                                            col,
                                        );
                                        resp.on_hover_text("Sign in to like on YouTube");
                                        ui.add_space(-3.0);
                                        ui.label(RichText::new(&d.likes).size(12.5).color(col))
                                            .on_hover_text("Sign in to like on YouTube");
                                    }
                                    if let Some(ryd) = props.ryd_votes.filter(|_| props.ryd_enabled)
                                    {
                                        let col = ui.visuals().error_fg_color;
                                        let tip = format!(
                                            "Estimated dislikes via Return YouTube Dislike ({} likes, rating {:.1}/5)",
                                            ryd.likes, ryd.rating
                                        );
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(18.0, 18.0),
                                            Sense::hover(),
                                        );
                                        paint_watch_action_icon(
                                            ui.painter(),
                                            r.center(),
                                            WatchActionIcon::ThumbDown,
                                            false,
                                            col,
                                        );
                                        resp.on_hover_text(tip.clone());
                                        ui.add_space(-3.0);
                                        ui.label(
                                            RichText::new(ryd.dislikes.to_string())
                                                .size(12.5)
                                                .color(col),
                                        )
                                        .on_hover_text(tip);
                                    }
                                });
                            });
                    }
                };
                let draw_share = |ui: &mut Ui, pop_anchors: &mut [Option<egui::Rect>; 3]| {
                    let share_resp = watch_icon_action_btn(
                        ui,
                        WatchActionIcon::Share,
                        false,
                        None,
                        tr!(phase6_share),
                        active_pop == Some(WatchMetaPop::Share),
                        37.0,
                        egui::CornerRadius::same(9),
                    )
                    .on_hover_text("Share or open in browser");
                    pop_anchors[0] = Some(share_resp.rect);
                    if share_resp.clicked() {
                        toggle_watch_meta_pop(ui.ctx(), WatchMetaPop::Share, now);
                    }
                };
                let draw_save = |ui: &mut Ui, pop_anchors: &mut [Option<egui::Rect>; 3]| {
                    let saved_any =
                        props.library_flags.in_watch_later || props.library_flags.in_favorites;
                    let save_resp = watch_icon_action_btn(
                        ui,
                        WatchActionIcon::Bookmark,
                        saved_any,
                        None,
                        if saved_any { "Saved" } else { "Save" },
                        active_pop == Some(WatchMetaPop::Save),
                        37.0,
                        egui::CornerRadius::same(9),
                    )
                    .on_hover_text(if saved_any {
                        "Saved — manage local library or playlists"
                    } else {
                        "Save to local library or playlists"
                    });
                    pop_anchors[1] = Some(save_resp.rect);
                    if save_resp.clicked() {
                        toggle_watch_meta_pop(ui.ctx(), WatchMetaPop::Save, now);
                    }
                };
                let draw_more = |ui: &mut Ui, pop_anchors: &mut [Option<egui::Rect>; 3]| {
                    let more_resp = watch_action_btn(
                        ui,
                        "•••",
                        active_pop == Some(WatchMetaPop::More),
                        37.0,
                        egui::CornerRadius::same(9),
                    )
                    .on_hover_text("More actions");
                    pop_anchors[2] = Some(more_resp.rect);
                    if more_resp.clicked() {
                        toggle_watch_meta_pop(ui.ctx(), WatchMetaPop::More, now);
                    }
                };
                if avail_w >= 760.0 {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        channel_group(ui, acts);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            draw_more(ui, &mut pop_anchors);
                            draw_save(ui, &mut pop_anchors);
                            draw_share(ui, &mut pop_anchors);
                            draw_like_dislike(ui, true, acts);
                        });
                    });
                } else {
                    channel_group(ui, acts);
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        draw_like_dislike(ui, false, acts);
                        draw_share(ui, &mut pop_anchors);
                        draw_save(ui, &mut pop_anchors);
                        draw_more(ui, &mut pop_anchors);
                    });
                }

                // Live / Upcoming / Live Chat / Undo Sponsor Skip row (only when applicable).
                let show_status_row = w.streams.is_live
                    || d.is_live
                    || d.is_upcoming
                    || props.has_live_chat
                    || props.can_undo_sponsor;
                if show_status_row {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if w.streams.is_live || d.is_live {
                            ui.colored_label(ui.visuals().error_fg_color, tr!(phase6_live));
                            if props.status.seekable
                                && !props.status.buffered_ranges.is_empty()
                                && ui.button(tr!(phase6_go_live)).clicked()
                            {
                                acts.push(UiAction::GoLive);
                            }
                        } else if d.is_upcoming {
                            let msg = if d.premiere_text.is_empty() {
                                "UPCOMING / PREMIERE".to_owned()
                            } else {
                                format!("UPCOMING / PREMIERE ({})", d.premiere_text)
                            };
                            ui.colored_label(ui.visuals().warn_fg_color, msg);
                        }
                        if props.has_live_chat
                            && ui
                                .selectable_label(props.live_chat_open, "Live Chat")
                                .clicked()
                        {
                            acts.push(UiAction::ToggleLiveChat);
                        }
                        if props.can_undo_sponsor && ui.button(tr!(phase6_undo_sponsor)).clicked() {
                            acts.push(UiAction::UndoSponsorSkip);
                        }
                    });
                }
                if props.live_chat_open {
                    ui.add_space(6.0);
                    egui::Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                        .corner_radius(egui::CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.label(RichText::new("Live Chat (Read-only)").strong().size(12.0));
                            egui::ScrollArea::vertical()
                                .id_salt("live-chat-scroll")
                                .max_height(180.0)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    for m in props.live_chat_messages {
                                        ui.horizontal_wrapped(|ui| {
                                            if !m.timestamp.is_empty() {
                                                ui.weak(&m.timestamp);
                                            }
                                            if !m.badges.is_empty() {
                                                ui.colored_label(
                                                    ui.visuals().warn_fg_color,
                                                    &m.badges,
                                                );
                                            }
                                            ui.strong(&m.author);
                                            ui.label(&m.text);
                                        });
                                    }
                                });
                        });
                }
                if !d.chapters.is_empty() {
                    ui.add_space(8.0);
                    chapters_bar_with_source(
                        ui,
                        &d.chapters,
                        d.chapters_official,
                        props.status.time_pos,
                        acts,
                    );
                }

                // Expandable Description card (12 px radius, 220 ms expand, 180 ms fade).
                let has_meta = !d.views.is_empty()
                    || !d.published.is_empty()
                    || !d.duration_text.is_empty()
                    || props.queue_pos.is_some();
                if has_meta || !d.description.is_empty() {
                    ui.add_space(12.0);
                    let desc_id = egui::Id::unique(("watch-desc-anim", w.streams.video_id.as_str()));
                    let can_expand = d.description.chars().count() > 220;
                    let exp_t = if can_expand {
                        super::design::timed_bool(ui, desc_id.with("exp"), *show_full_desc, 0.22)
                    } else {
                        0.0
                    };
                    let fade_t = if can_expand {
                        super::design::timed_bool(ui, desc_id.with("fade"), *show_full_desc, 0.18)
                    } else {
                        1.0
                    };
                    egui::Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                        .corner_radius(egui::CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(15, 13))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if has_meta {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    if !d.views.is_empty() {
                                        ui.label(
                                            RichText::new(&d.views)
                                                .size(12.0)
                                                .strong()
                                                .color(ui.visuals().text_color()),
                                        );
                                    }
                                    if !d.published.is_empty() {
                                        ui.label(
                                            RichText::new(&d.published)
                                                .size(12.0)
                                                .strong()
                                                .color(ui.visuals().text_color()),
                                        );
                                    }
                                    if !d.duration_text.is_empty() {
                                        ui.label(
                                            RichText::new(&d.duration_text)
                                                .size(12.0)
                                                .color(ui.visuals().weak_text_color()),
                                        );
                                    }
                                    if let Some(qpos) = props.queue_pos {
                                        ui.label(
                                            RichText::new(format!(
                                                "Queue {}/{}",
                                                qpos + 1,
                                                props.queue_len
                                            ))
                                            .size(12.0)
                                            .color(ui.visuals().hyperlink_color),
                                        );
                                    }
                                });
                                if !d.description.is_empty() {
                                    ui.add_space(7.0);
                                }
                            }
                            if !d.description.is_empty() {
                                let w_key = (ui.available_width() / 16.0).round() as i32;
                                let heights_key = desc_id.with(("h", w_key));
                                let (mut collapsed_h, mut full_h) = ui
                                    .data(|d| d.get_temp::<(f32, f32)>(heights_key))
                                    .unwrap_or((60.0, 140.0));
                                if !can_expand {
                                    paint_rich_text_interactive(ui, &d.description, acts);
                                } else if exp_t <= 0.001 {
                                    let preview: String = format!(
                                        "{}...",
                                        d.description.chars().take(220).collect::<String>()
                                    );
                                    let r = ui
                                        .vertical(|ui| {
                                            paint_rich_text_interactive(ui, &preview, acts);
                                        })
                                        .response
                                        .rect;
                                    collapsed_h = r.height().max(20.0);
                                } else if exp_t >= 0.999 {
                                    let r = ui
                                        .vertical(|ui| {
                                            paint_rich_text_interactive(ui, &d.description, acts);
                                        })
                                        .response
                                        .rect;
                                    full_h = r.height().max(collapsed_h);
                                } else {
                                    let shown_h = (collapsed_h
                                        + (full_h.max(collapsed_h + 24.0) - collapsed_h) * exp_t)
                                        .max(20.0);
                                    let slot = ui
                                        .allocate_exact_size(
                                            vec2(ui.available_width(), shown_h),
                                            Sense::hover(),
                                        )
                                        .0;
                                    let mut clip_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(slot)
                                            .layout(egui::Layout::top_down(egui::Align::Min)),
                                    );
                                    clip_ui.set_clip_rect(slot.intersect(ui.clip_rect()));
                                    clip_ui.multiply_opacity(0.65 + 0.35 * fade_t);
                                    paint_rich_text_interactive(&mut clip_ui, &d.description, acts);
                                }
                                ui.data_mut(|data| {
                                    data.insert_temp(heights_key, (collapsed_h, full_h));
                                });
                                if can_expand {
                                    ui.add_space(6.0);
                                    let toggle_lbl = if *show_full_desc {
                                        "Show less ▴"
                                    } else {
                                        "Show more ▾"
                                    };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(toggle_lbl)
                                                    .size(12.5)
                                                    .strong()
                                                    .color(ui.visuals().text_color()),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        *show_full_desc = !*show_full_desc;
                                    }
                                }
                            }
                        });
                }

                // Render anchored Share / Save / More popovers (outside ScrollArea clip).
                if let Some(pop_st) = ui
                    .ctx()
                    .data(|d| d.get_temp::<WatchMetaPopState>(watch_meta_pop_id()))
                {
                    let anchor_opt = match pop_st.open {
                        WatchMetaPop::Share => pop_anchors[0],
                        WatchMetaPop::Save => pop_anchors[1],
                        WatchMetaPop::More => pop_anchors[2],
                    };
                    if let Some(anchor) = anchor_opt {
                        let ctx = ui.ctx().clone();
                        draw_watch_meta_popover(&ctx, anchor, pop_st, now, |ui, close| {
                            match pop_st.open {
                                WatchMetaPop::Share => {
                                    if watch_pop_item(ui, tr!(phase6_copy_link), false) {
                                        acts.push(UiAction::CopyVideoLink {
                                            video_id: w.streams.video_id.clone(),
                                            start: None,
                                        });
                                        *close = true;
                                    }
                                    if watch_pop_item(ui, tr!(phase6_copy_timestamp), false) {
                                        acts.push(UiAction::CopyVideoLink {
                                            video_id: w.streams.video_id.clone(),
                                            start: Some(props.status.time_pos.max(0.0) as u64),
                                        });
                                        *close = true;
                                    }
                                    if watch_pop_item(ui, tr!(phase6_open_browser), false) {
                                        acts.push(UiAction::OpenVideoInBrowser(
                                            w.streams.video_id.clone(),
                                        ));
                                        *close = true;
                                    }
                                }
                                WatchMetaPop::Save => {
                                    watch_pop_section(ui, "LOCAL LIBRARY");
                                    if watch_pop_item(
                                        ui,
                                        tr!(library_watch_later_2),
                                        props.library_flags.in_watch_later,
                                    ) {
                                        acts.push(UiAction::ToggleWatchLaterCurrent);
                                        *close = true;
                                    }
                                    if watch_pop_item(
                                        ui,
                                        "Favorites",
                                        props.library_flags.in_favorites,
                                    ) {
                                        acts.push(UiAction::ToggleFavoriteCurrent);
                                        *close = true;
                                    }
                                    for p in props
                                        .playlists
                                        .iter()
                                        .filter(|c| c.kind == CollectionKind::Playlist)
                                    {
                                        if watch_pop_item(
                                            ui,
                                            &format!("Add to playlist · {}", p.name),
                                            false,
                                        ) {
                                            acts.push(UiAction::AddCurrentToPlaylist(p.id));
                                            *close = true;
                                        }
                                    }
                                    if props.signed_in {
                                        watch_pop_divider(ui);
                                        watch_pop_section(ui, "GOOGLE ACCOUNT");
                                        if watch_pop_item(ui, "Save to YT Watch Later", false) {
                                            acts.push(UiAction::AccountPerform(
                                                AccountActionKind::AddToPlaylist {
                                                    playlist_id: "WL".into(),
                                                    video_id: w.streams.video_id.clone(),
                                                },
                                            ));
                                            *close = true;
                                        }
                                    }
                                }
                                WatchMetaPop::More => {
                                    watch_pop_section(ui, "QUEUE");
                                    if watch_pop_item(ui, tr!(phase6_play_next), false) {
                                        acts.push(UiAction::Enqueue {
                                            video_id: w.streams.video_id.clone(),
                                            next: true,
                                        });
                                        *close = true;
                                    }
                                    if watch_pop_item(ui, tr!(library_add_to_queue), false) {
                                        acts.push(UiAction::Enqueue {
                                            video_id: w.streams.video_id.clone(),
                                            next: false,
                                        });
                                        *close = true;
                                    }
                                    if props.queue_len > 0 {
                                        if watch_pop_item(ui, "Previous in queue", false) {
                                            acts.push(UiAction::PrevQueue);
                                            *close = true;
                                        }
                                        if watch_pop_item(ui, "Next in queue", false) {
                                            acts.push(UiAction::NextQueue);
                                            *close = true;
                                        }
                                    }
                                    watch_pop_divider(ui);
                                    watch_pop_section(ui, "VIDEO");
                                    let is_watched = props.watched_ids.contains(&w.streams.video_id);
                                    if watch_pop_item(ui, "Mark watched", is_watched) {
                                        acts.push(UiAction::MarkWatched {
                                            card: VideoCard {
                                                id: w.streams.video_id.clone(),
                                                title: d.title.clone(),
                                                channel: d.channel.clone(),
                                                channel_id: d.channel_id.clone(),
                                                duration: d.duration_text.clone(),
                                                ..Default::default()
                                            },
                                            watched: !is_watched,
                                        });
                                        *close = true;
                                    }
                                    if !d.channel_id.is_empty()
                                        && watch_pop_item(
                                            ui,
                                            "SponsorBlock channel whitelist",
                                            props.sb_channel_excluded,
                                        )
                                    {
                                        acts.push(UiAction::ToggleSbExcludeCurrentChannel);
                                        *close = true;
                                    }
                                    if props.status.duration > 15.0
                                        && props.status.time_pos >= 5.0
                                        && watch_pop_item(ui, "Restart from 0:00", false)
                                    {
                                        acts.push(UiAction::RestartVideo);
                                        *close = true;
                                    }
                                    if props.signed_in && crate::api::is_channel_id(&d.channel_id) {
                                        watch_pop_divider(ui);
                                        watch_pop_section(ui, "GOOGLE ACCOUNT");
                                        // FP4.6C: the verified subscription state for
                                        // this video's channel, same shared state the
                                        // Channel and Shorts views show.
                                        match props.account_subscribed {
                                            Some(true) => {
                                                watch_pop_status(ui, "Subscribed (Account)", true);
                                            }
                                            Some(false) => {
                                                watch_pop_status(ui, "Not subscribed (Account)", false);
                                            }
                                            None => {
                                                watch_pop_status(ui, "Subscription: Unknown", false);
                                            }
                                        }
                                        if watch_pop_item(ui, "Subscribe (YT)", false) {
                                            acts.push(UiAction::AccountPerform(
                                                AccountActionKind::SubscribeChannel(
                                                    d.channel_id.clone(),
                                                ),
                                            ));
                                            *close = true;
                                        }
                                        if watch_pop_item(ui, "Unsubscribe (YT)", false) {
                                            acts.push(UiAction::AccountPerform(
                                                AccountActionKind::UnsubscribeChannel(
                                                    d.channel_id.clone(),
                                                ),
                                            ));
                                            *close = true;
                                        }
                                    }
                                }
                            }
                        });
                    }
                }

                if !props.caption_cues.is_empty() {
                    ui.add_space(12.0);
                    super::discovery::transcript(
                        ui,
                        &w.streams.video_id,
                        props.caption_track,
                        props.caption_cues,
                        props.status.time_pos,
                        acts,
                    );
                }
                if comments_section(
                    ui,
                    props.comments,
                    &d.comment_sorts,
                    props.expanded_comments,
                    props.loading_comments,
                    props.has_more_comments,
                    comment_heights,
                    props.replies.as_ref(),
                    thumbs,
                    acts,
                ) {
                    acts.push(UiAction::LoadMoreComments);
                }
                if !wide && !visible_related.is_empty() {
                    ui.add_space(20.0);
                    let div = ui
                        .allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover())
                        .0;
                    ui.painter().line_segment(
                        [div.left_center(), div.right_center()],
                        Stroke::new(1.0, ui.visuals().window_stroke.color),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Up next").size(17.0).strong());
                        if let Some(qpos) = props.queue_pos {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Queue {}/{}",
                                            qpos + 1,
                                            props.queue_len
                                        ))
                                        .size(12.0)
                                        .color(ui.visuals().weak_text_color()),
                                    );
                                },
                            );
                        }
                    });
                    ui.add_space(8.0);
                    ui.allocate_ui(vec2(ui.available_width(), 360.0), |ui| {
                        related_list_scrolled(ui, visible_related, card_ctx, Some(thumbs), acts);
                    });
                    ui.add_space(6.0);
                    related_pager(ui, d, props.loading_related, acts);
                }
            }
        });

    if let Some((right, rail_alpha)) = right_rect {
        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        right_ui.set_clip_rect(right);
        let controls_alpha = props.fx.as_ref().map_or(1.0, |f| f.controls_alpha);
        let combined = rail_alpha * controls_alpha;
        if combined < 1.0 {
            right_ui.set_opacity(combined);
        }
        let pad_l = if full.width() >= 1190.0 { 10.0 } else { 6.0 };
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: pad_l as i8,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .show(&mut right_ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Up next").size(17.0).strong());
                    if let Some(qpos) = props.queue_pos {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("Queue {}/{}", qpos + 1, props.queue_len))
                                    .size(12.0)
                                    .color(ui.visuals().weak_text_color()),
                            );
                        });
                    }
                });
                ui.add_space(8.0);
                if let Some(w) = props.watch {
                    if !w.details.related.is_empty() || !visible_related.is_empty() {
                        related_list_scrolled(ui, visible_related, card_ctx, Some(thumbs), acts);
                    } else if props.loading_related {
                        skeleton_related(ui, 8);
                    }
                    ui.add_space(6.0);
                    related_pager(ui, &w.details, props.loading_related, acts);
                } else if props.loading_watch || props.loading_related {
                    skeleton_related(ui, 8);
                }
            });
    }
    ui.allocate_rect(full, Sense::hover());
}

#[cfg(test)]
mod watch_action_icon_tests {
    use super::*;

    fn shape_has_filled_path(shapes: &[egui::epaint::ClippedShape]) -> bool {
        shapes
            .iter()
            .any(|cs| matches!(&cs.shape, egui::Shape::Path(p) if p.fill != Color32::TRANSPARENT))
    }

    #[test]
    fn watch_icon_buttons_are_compact_and_toggle_filled_state() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(400.0, 200.0),
            )),
            ..Default::default()
        };
        let mut share_rect = egui::Rect::NOTHING;
        let mut save_rect = egui::Rect::NOTHING;
        let mut out_empty = ctx.run_ui(raw.clone(), |ui| {
            let s = watch_icon_action_btn(
                ui,
                WatchActionIcon::Share,
                false,
                None,
                "Share",
                false,
                37.0,
                egui::CornerRadius::same(9),
            );
            share_rect = s.rect;
            let b = watch_icon_action_btn(
                ui,
                WatchActionIcon::Bookmark,
                false,
                None,
                "Save",
                false,
                37.0,
                egui::CornerRadius::same(9),
            );
            save_rect = b.rect;
            let _ = watch_icon_action_btn(
                ui,
                WatchActionIcon::ThumbUp,
                false,
                None,
                "Like",
                false,
                37.0,
                egui::CornerRadius::same(9),
            );
        });
        out_empty.textures_delta.clear();
        assert!((share_rect.width() - 37.0).abs() < 0.01);
        assert!((save_rect.width() - 37.0).abs() < 0.01);
        assert!(!shape_has_filled_path(&out_empty.shapes));

        let mut out_filled = ctx.run_ui(raw, |ui| {
            let _ = watch_icon_action_btn(
                ui,
                WatchActionIcon::Bookmark,
                true,
                None,
                "Saved",
                false,
                37.0,
                egui::CornerRadius::same(9),
            );
            let _ = watch_icon_action_btn(
                ui,
                WatchActionIcon::ThumbUp,
                true,
                Some("1.2K"),
                "Liked",
                true,
                37.0,
                egui::CornerRadius::same(9),
            );
            let _ = watch_icon_action_btn(
                ui,
                WatchActionIcon::ThumbDown,
                true,
                None,
                "Disliked",
                true,
                37.0,
                egui::CornerRadius::same(9),
            );
        });
        out_filled.textures_delta.clear();
        assert!(shape_has_filled_path(&out_filled.shapes));
    }

    #[test]
    fn watch_share_popover_item_clicks_and_closes() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let anchor = egui::Rect::from_min_size(egui::pos2(260.0, 20.0), vec2(37.0, 37.0));
        let pop = WatchMetaPopState {
            open: WatchMetaPop::Share,
            opened_at: 0.0,
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0));
        let frame_input = |time: f64, events| egui::RawInput {
            screen_rect: Some(screen),
            time: Some(time),
            events,
            ..Default::default()
        };
        ctx.data_mut(|d| d.insert_temp(watch_meta_pop_id(), pop));
        let mut out = ctx.run_ui(frame_input(1.0, Vec::new()), |ui| {
            draw_watch_meta_popover(ui.ctx(), anchor, pop, 1.0, |ui, _close| {
                let _ = watch_pop_item(ui, "Copy link", false);
            });
        });
        out.textures_delta.clear();
        // Capture click coordinates on the settled second frame (egui::Area adjusts position after frame 1).
        let mut item_rect = egui::Rect::NOTHING;
        let mut out = ctx.run_ui(frame_input(1.02, Vec::new()), |ui| {
            draw_watch_meta_popover(ui.ctx(), anchor, pop, 1.02, |ui, _close| {
                item_rect = ui.cursor();
                let _ = watch_pop_item(ui, "Copy link", false);
            });
        });
        out.textures_delta.clear();
        let ak_center = out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes.iter().find_map(|(_, n)| {
                (n.label() == Some("Copy link"))
                    .then_some(n.bounds()?)
                    .map(|b| {
                        egui::pos2(
                            (b.x0 as f32 + b.x1 as f32) * 0.5,
                            (b.y0 as f32 + b.y1 as f32) * 0.5,
                        )
                    })
            })
        });
        let fallback = egui::pos2(item_rect.left() + 40.0, item_rect.top() + 17.0);
        let click_pos = ak_center.unwrap_or(fallback);
        let press = frame_input(
            1.04,
            vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let mut out = ctx.run_ui(press, |ui| {
            draw_watch_meta_popover(ui.ctx(), anchor, pop, 1.04, |ui, _close| {
                let _ = watch_pop_item(ui, "Copy link", false);
            });
        });
        out.textures_delta.clear();
        let release = frame_input(
            1.06,
            vec![egui::Event::PointerButton {
                pos: click_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let mut clicked = false;
        let mut out = ctx.run_ui(release, |ui| {
            draw_watch_meta_popover(ui.ctx(), anchor, pop, 1.06, |ui, close| {
                if watch_pop_item(ui, "Copy link", false) {
                    clicked = true;
                    *close = true;
                }
            });
        });
        out.textures_delta.clear();
        let still_open = ctx
            .data(|d| d.get_temp::<WatchMetaPopState>(watch_meta_pop_id()))
            .is_some();
        assert!(
            clicked,
            "Share popover item must fire click (click_pos={click_pos:?}, item_rect={item_rect:?}, still_open={still_open})"
        );
        assert!(!still_open, "Share popover must close after item click");
    }

    #[test]
    fn watch_thumb_candidates_upgrade_4_3_hqdefault_and_cover_crop_trims_bars() {
        let cands = watch_thumb_candidates(
            "aqz-KE-bpKQ",
            "https://i.ytimg.com/vi/aqz-KE-bpKQ/hqdefault.jpg",
        );
        assert_eq!(
            cands[0],
            "https://i.ytimg.com/vi/aqz-KE-bpKQ/maxresdefault.jpg"
        );
        assert_eq!(cands[1], "https://i.ytimg.com/vi/aqz-KE-bpKQ/hq720.jpg");
        assert!(cands.iter().any(|u| u.ends_with("/mqdefault.jpg")));
        assert!(cands.iter().any(|u| u.ends_with("/hqdefault.jpg")));

        // Center-cropping 480x360 (4:3 hqdefault with baked-in bars) into 16:9 trims 12.5% top/bottom.
        let uv = super::super::shorts::cover_uv(vec2(480.0, 360.0), vec2(1280.0, 720.0));
        assert_eq!(uv.min.x, 0.0);
        assert_eq!(uv.max.x, 1.0);
        assert!((uv.min.y - 0.125).abs() < 0.005);
        assert!((uv.max.y - 0.875).abs() < 0.005);
    }

    #[test]
    fn up_next_skeleton_renders_rows_while_watch_loads() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    vec2(360.0, 640.0),
                )),
                ..Default::default()
            },
            |ui| {
                skeleton_related(ui, 6);
            },
        );
        out.textures_delta.clear();
        let rect_count = out
            .shapes
            .iter()
            .filter(|cs| matches!(cs.shape, egui::Shape::Rect(_)))
            .count();
        // Each skeleton row paints 1 thumbnail + 4 text placeholder bars = 5 rects.
        assert!(
            rect_count >= 20,
            "expected shimmering skeleton rects under Up next, got {rect_count}"
        );
    }
}
