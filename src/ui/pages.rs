use std::collections::HashSet;

use eframe::egui::{self, Color32, RichText, Sense, Stroke, Ui, Vec2, vec2};

use crate::api::{
    AccountActionKind, CaptionCue, Comment, DeArrowInfo, DiscoveryLink, DynamicRange, FeedEntry,
    LiveChatMessage, RydVotes, SkipSegment, VideoCard, WatchLoad, active_caption,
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
    CONTENT_FADE_SECS, CardViewCtx, SearchScrollState, card_menu_open_for,
    chapters_bar_with_source, draw_card_action_menu, draw_search_link_menu, home_grid_scrolled,
    open_card_menu, open_search_link_menu, paint_caption_overlay_styled, paint_clamped_title,
    paint_dots_btn, paint_related_row, paint_rich_text_interactive, search_entries_scrolled,
    search_link_menu_open_for, skeleton_home, skeleton_related, skeleton_search,
    video_grid_scrolled,
};
use super::controls::{RepliesView, watch_comments_section, watch_overlay_controls};
use super::helpers::{UiAction, WatchControls, fit_aspect, fmt_time};
use super::home::{
    HOME_CARD_TEXT_GAP, HOME_GRID_GAP_X, HOME_GRID_GAP_Y, HOME_GRID_META_H, HOME_SHORTS_ICON_SIZE,
    HOME_STREAM_GAP, HomeBlock, HomeGridItem, HomePalette, draw_home_shorts_shelf,
    group_home_entries, home_palette, paint_chevron_arrow, paint_home_channel_card,
    paint_home_collection_card, paint_home_video_card, paint_playlist_or_mix_glyph,
    paint_shorts_brand_icon,
};
use super::shorts;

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
    /// Controls opacity fade-in over the final 80 ms of the morph.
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
    pub account_playlists: Option<&'a super::account_library::AccountPlaylistMenuCtx<'a>>,
    pub download_private: bool,
    /// Explicit backend download authorization flag (`None` until backend
    /// provides a per-video authorization contract).
    pub download_authorized: Option<bool>,
    /// D2B: the active profile's remembered external download folder
    /// (empty = none) — prefilled by the Download dialog it opens.
    pub downloads_external_dir: String,
    pub offline_notice: Option<&'a str>,
    pub queue_pos: Option<usize>,
    pub queue_len: usize,
    pub comments: &'a [Comment],
    pub expanded_comments: &'a HashSet<String>,
    pub loading_comments: bool,
    pub replies: Option<RepliesView<'a>>,
    pub has_more_comments: bool,
    pub comments_token: Option<&'a str>,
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
    /// FP4.7: advertised tier of the playing stream (`current_quality_tier`).
    pub playing_tier: u64,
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
    let hide_media = fx.is_some_and(|f| f.hide_media) && !pip_open;
    if !hide_media {
        super::motion::record_surface(ui.ctx(), if audio_only { stage_rect } else { rect }, 0.0);
    }
    let backdrop = if hide_media {
        fx.map_or(1.0, |f| f.morph_t)
    } else {
        1.0
    };
    ui.painter()
        .rect_filled(stage_rect, 0.0, Color32::BLACK.gamma_multiply(backdrop));
    // ponytail: native PiP owns the only texture immediately; interpolate the handoff message until cross-window composition is available.
    let pip_t = super::design::smoothstep(super::motion::phase(
        ui,
        egui::Id::unique("watch-pip-handoff"),
        pip_open,
        super::design::MORPH_SECS,
    ));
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
        // Native viewport presents the frame. Only paint the handoff below.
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
    if pip_t > 0.0 && !audio_only && !hide_media {
        if !pip_open {
            ui.painter()
                .rect_filled(stage_rect, 0., Color32::BLACK.gamma_multiply(pip_t));
        }
        ui.painter().text(
            stage_rect.center(),
            egui::Align2::CENTER_CENTER,
            "Playing in Picture-in-Picture window (click to return)",
            egui::FontId::proportional(15.0),
            Color32::from_gray(200).gamma_multiply(pip_t),
        );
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
        let m_rect = super::motion::rect(from, target, t);
        if t < 1.0 {
            let radius = fx.morph_start_radius * (1.0 - t);
            super::motion::record_surface(ui.ctx(), m_rect, radius);
            let r_px = radius.max(0.0).round() as u8;
            let mut overlay = super::motion::surface_ui(ui, m_rect);
            let ui = &mut overlay;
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
                if thumb_xfade_t < 1.0
                    && let (Some(cache), Some(url)) = (thumbs.as_mut(), fx.placeholder_url)
                {
                    cache.paint_cover(ui, m_rect, url, radius);
                }
                egui::Image::new(egui::load::SizedTexture::new(id, m_rect.size()))
                    .uv(super::shorts::cover_uv(draw_size, m_rect.size()))
                    .tint(Color32::WHITE.gamma_multiply(thumb_xfade_t))
                    .corner_radius(rounding)
                    .paint_at(ui, m_rect);
            } else if let (Some(cache), Some(url)) = (
                thumbs.as_mut(),
                fx.placeholder_url.filter(|u| !u.is_empty()),
            ) {
                if let Some((tid, sz)) = cache.texture(ui, m_rect, url) {
                    egui::Image::new(egui::load::SizedTexture::new(tid, m_rect.size()))
                        .uv(if fx.morph_square_crop && t == 0.0 {
                            square_crop_uv(sz)
                        } else {
                            super::shorts::cover_uv(sz, m_rect.size())
                        })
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
        && !hide_media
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
    dvr_enabled: bool,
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

    let dark = ctx.global_style().visuals.dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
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
                    if dark {
                        Color32::from_white_alpha(12)
                    } else {
                        Color32::from_black_alpha(14)
                    },
                );
                ui.painter().rect_stroke(
                    r,
                    egui::CornerRadius::same(RADIUS),
                    Stroke::new(
                        1.5,
                        if dark {
                            Color32::from_white_alpha(70)
                        } else {
                            Color32::from_black_alpha(70)
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
            });
    }

    // D4B.1: archived broadcasts seek like finite videos (`is_live` is now
    // fed only for active broadcasts); DVR seeks need reported ranges.
    let seekable = status.seekable
        && status.duration > 0.0
        && (!is_live || (dvr_enabled && !status.buffered_ranges.is_empty()));
    let card_bg = if dark {
        Color32::from_rgb(20, 22, 27)
    } else {
        Color32::from_rgb(248, 248, 248)
    };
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
                .stroke(Stroke::new(
                    1.0,
                    fade_card(if dark {
                        Color32::from_white_alpha(30)
                    } else {
                        pp.border
                    }),
                ))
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
                        Stroke::new(
                            1.0,
                            if dark {
                                Color32::from_white_alpha(18)
                            } else {
                                pp.divider
                            },
                        ),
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
                        egui::Label::new(RichText::new(title).strong().size(13.0).color(if dark {
                            Color32::from_gray(242)
                        } else {
                            pp.text
                        }))
                        .truncate(),
                    );
                    row.add(
                        egui::Label::new(RichText::new(channel).size(11.5).color(if dark {
                            Color32::from_gray(165)
                        } else {
                            pp.muted
                        }))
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
                        if dark {
                            Color32::from_gray(230)
                        } else {
                            pp.text
                        }
                    } else if dark {
                        Color32::from_white_alpha(90)
                    } else {
                        Color32::from_black_alpha(110)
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
    dvr_enabled: bool,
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

    let dark = ctx.global_style().visuals.dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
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
                ui.painter().rect_filled(
                    r,
                    snap_radius,
                    if dark {
                        Color32::from_white_alpha(12)
                    } else {
                        Color32::from_black_alpha(14)
                    },
                );
                ui.painter().rect_stroke(
                    r,
                    snap_radius,
                    Stroke::new(
                        1.5,
                        if dark {
                            Color32::from_white_alpha(65)
                        } else {
                            Color32::from_black_alpha(70)
                        },
                    ),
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
    let card_bg = if dark {
        Color32::from_rgb(20, 22, 27)
    } else {
        Color32::from_rgb(248, 248, 248)
    };
    let seekable = status.seekable
        && status.duration > 0.0
        && (!is_live || (dvr_enabled && !status.buffered_ranges.is_empty()));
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
                .stroke(Stroke::new(
                    1.0,
                    fade_card(if dark {
                        Color32::from_white_alpha(30)
                    } else {
                        pp.border
                    }),
                ))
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
                    egui::Label::new(RichText::new(title).strong().size(13.0).color(fade_card(
                        if dark {
                            Color32::from_gray(242)
                        } else {
                            pp.text
                        },
                    )))
                    .truncate(),
                );
                meta_ui.add(
                    egui::Label::new(RichText::new(channel).size(11.5).color(fade_card(if dark {
                        Color32::from_gray(165)
                    } else {
                        pp.muted
                    })))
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
                        .color(fade_card(if dark {
                            Color32::from_gray(135)
                        } else {
                            pp.muted
                        })),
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
    pub entries: &'a [FeedEntry],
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
    let appearance = egui::Id::unique("search-content-appear");
    if props.entries.is_empty() {
        ui.data_mut(|d| d.remove::<(egui::Id, f64)>(appearance));
    }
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
        let u = super::motion::enter(ui, appearance, egui::Id::unique(props.query), 0.20);
        let start = super::motion::PaintStart::here(ui);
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
        if u < 1.0 {
            start.effect(
                ui.ctx(),
                vec2(0., 14.0 * (1.0 - super::design::smoothstep(u))),
                super::motion::metadata(u),
            );
        }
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
        // D4B.1: the LIVE badge/readout key on the *active* broadcast only —
        // legacy `is_live` stays true forever on archived broadcasts.
        is_live: props.watch.is_some_and(|w| w.streams.is_active_live),
        dvr_enabled: props.watch.is_some_and(|w| w.streams.is_live_dvr_enabled),
        quality: props.quality,
        variants: props.video_variants,
        playing_tier: props.playing_tier,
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

/// Distance (logical px) from the bottom of a Watch scroll container that triggers
/// automatic continuation fetching for recommendations and top-level comments.
pub const WATCH_AUTO_LOAD_PX: f32 = 120.0;
const WATCH_SHORTS_GAP: f32 = 10.0;
const WATCH_SHORTS_RADIUS: f32 = 8.0;
const WATCH_SHORTS_META_H: f32 = 58.0;
const WATCH_ARROW_W: f32 = 27.0;
const WATCH_ARROW_H: f32 = 27.0;

pub(crate) fn watch_comments_collapsed_id() -> egui::Id {
    egui::Id::unique("watch-comments-collapsed")
}

/// Responsive Watch Shorts shelf metrics (`2:3` portrait cards, `10 px` gap).
/// Matches the approved breakpoints: 1 (`<=210`), 2 (`<460`, standard narrow
/// Up Next rail), 3 (`>=460`), 4 (`>=660`), 5 (`>=850`).
pub(crate) fn watch_shorts_shelf_metrics(avail_w: f32) -> (usize, f32, f32) {
    let safe_w = avail_w.max(120.0);
    let visible: usize = if safe_w >= 850.0 {
        5
    } else if safe_w >= 660.0 {
        4
    } else if safe_w >= 460.0 {
        3
    } else if safe_w > 210.0 {
        2
    } else {
        1
    };
    let gap = WATCH_SHORTS_GAP;
    let card_w = ((safe_w - gap * visible.saturating_sub(1) as f32) / visible as f32).max(84.0);
    (visible, gap, card_w)
}

/// Proportional Watch side-by-side sizing constants (logical px).
pub const WATCH_PLAYER_MIN_W: f32 = 652.0;
pub const WATCH_PLAYER_MAX_W: f32 = 1337.0;
pub const WATCH_THUMB_MIN_W: f32 = 200.0;
pub const WATCH_THUMB_MAX_W: f32 = 324.844;
const WATCH_MAIN_PAD_R: f32 = 8.0;
const WATCH_COL_GAP: f32 = 20.0;
const WATCH_RAIL_PAD_L: f32 = 8.0;
/// Metadata text, row padding, 3-dots menu, and scrollbar clearance in the Up Next rail.
const WATCH_META_RESERVE: f32 = 200.0;
const WATCH_SIDE_OVERHEAD: f32 =
    WATCH_MAIN_PAD_R + WATCH_COL_GAP + WATCH_RAIL_PAD_L + WATCH_META_RESERVE;
pub const WATCH_SIDE_BY_SIDE_MIN_W: f32 =
    WATCH_PLAYER_MIN_W + WATCH_THUMB_MIN_W + WATCH_SIDE_OVERHEAD;
pub const WATCH_SIDE_BY_SIDE_MAX_W: f32 =
    WATCH_PLAYER_MAX_W + WATCH_THUMB_MAX_W + WATCH_SIDE_OVERHEAD;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WatchLayoutMetrics {
    pub side_by_side: bool,
    pub t: f32,
    pub player_w: f32,
    pub thumb_w: f32,
    pub thumb_h: f32,
    pub left_w: f32,
    pub right_w: f32,
    pub gap: f32,
    pub total_w: f32,
}

/// Computes responsive Watch dimensions strictly from available content width.
/// Independent of window height, video aspect ratio, and overlay drawer state.
pub(crate) fn watch_layout_metrics(content_w: f32) -> WatchLayoutMetrics {
    if content_w < WATCH_SIDE_BY_SIDE_MIN_W {
        let player_w = (content_w - WATCH_MAIN_PAD_R).max(160.0);
        let (thumb_w, thumb_h) = watch_thumb_size(player_w);
        let safe_w = content_w.max(160.0);
        return WatchLayoutMetrics {
            side_by_side: false,
            t: 0.0,
            player_w,
            thumb_w,
            thumb_h,
            left_w: safe_w,
            right_w: 0.0,
            gap: 0.0,
            total_w: safe_w,
        };
    }
    let t = ((content_w - WATCH_SIDE_BY_SIDE_MIN_W)
        / (WATCH_SIDE_BY_SIDE_MAX_W - WATCH_SIDE_BY_SIDE_MIN_W))
        .clamp(0.0, 1.0);
    let player_w = WATCH_PLAYER_MIN_W + (WATCH_PLAYER_MAX_W - WATCH_PLAYER_MIN_W) * t;
    let thumb_w = WATCH_THUMB_MIN_W + (WATCH_THUMB_MAX_W - WATCH_THUMB_MIN_W) * t;
    let thumb_h = thumb_w * (9.0 / 16.0);
    let left_w = player_w + WATCH_MAIN_PAD_R;
    let right_w = WATCH_RAIL_PAD_L + thumb_w + WATCH_META_RESERVE;
    let gap = WATCH_COL_GAP;
    WatchLayoutMetrics {
        side_by_side: true,
        t,
        player_w,
        thumb_w,
        thumb_h,
        left_w,
        right_w,
        gap,
        total_w: left_w + gap + right_w,
    }
}

fn watch_thumb_size(avail_w: f32) -> (f32, f32) {
    if avail_w >= 460.0 {
        (160.0, 90.0)
    } else if avail_w >= 305.0 {
        (128.0, 72.0)
    } else {
        (105.0, 59.0)
    }
}

fn should_auto_load_token(
    ctx: &egui::Context,
    key: egui::Id,
    video_id: &str,
    token: Option<&str>,
    loading: bool,
    near_bottom: bool,
) -> bool {
    let Some(tok) = token else {
        ctx.data_mut(|d| d.remove::<(String, String)>(key));
        return false;
    };
    if loading || !near_bottom {
        return false;
    }
    let already = ctx
        .data(|d| d.get_temp::<(String, String)>(key))
        .is_some_and(|(v, t)| v == video_id && t == tok);
    if already {
        return false;
    }
    ctx.data_mut(|d| d.insert_temp(key, (video_id.to_owned(), tok.to_owned())));
    true
}

#[allow(clippy::too_many_arguments)]
fn paint_watch_collection_row(
    ui: &mut Ui,
    link: &DiscoveryLink,
    is_mix: bool,
    thumb_w: f32,
    thumb_h: f32,
    pal: &HomePalette,
    thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let row_w = ui.available_width().max(200.0);
    let row_h = thumb_h + 18.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &link.title));
    let menu_open = search_link_menu_open_for(ui.ctx(), &link.target);
    let hov_t = super::design::timed_bool(
        ui,
        resp.id.with("wcol-hov"),
        resp.hovered() || resp.has_focus() || menu_open,
        0.14,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hov_t > 0.01 {
        let bg = ui.visuals().widgets.hovered.bg_fill.gamma_multiply(hov_t);
        let stroke_col = ui.visuals().window_stroke.color.gamma_multiply(hov_t);
        ui.painter().rect(
            rect,
            egui::CornerRadius::same(9),
            bg,
            Stroke::new(1.0, stroke_col),
            egui::StrokeKind::Inside,
        );
    }

    // Stacked cover layers (`rel-playlist` offset plates above the main thumb).
    let thumb_y = rect.min.y + 11.0;
    let thumb_rect = egui::Rect::from_min_size(
        egui::pos2(rect.min.x + 4.0, thumb_y),
        vec2(thumb_w, thumb_h),
    );
    let stack_2 = egui::Rect::from_min_size(
        egui::pos2(thumb_rect.left() + 8.0, thumb_rect.top() - 6.0),
        vec2((thumb_w - 16.0).max(20.0), 10.0),
    );
    let stack_1 = egui::Rect::from_min_size(
        egui::pos2(thumb_rect.left() + 4.0, thumb_rect.top() - 3.0),
        vec2((thumb_w - 8.0).max(24.0), 10.0),
    );
    ui.painter().rect(
        stack_2,
        egui::CornerRadius::same(5),
        pal.stack_bg.gamma_multiply(0.75),
        Stroke::new(0.7, pal.stack_stroke.gamma_multiply(0.75)),
        egui::StrokeKind::Inside,
    );
    ui.painter().rect(
        stack_1,
        egui::CornerRadius::same(6),
        pal.stack_bg,
        Stroke::new(0.8, pal.stack_stroke),
        egui::StrokeKind::Inside,
    );

    if !link.thumb_url.is_empty()
        && let Some(cache) = thumbs
    {
        cache.paint(ui, thumb_rect, &link.thumb_url, 7.0);
    } else {
        ui.painter().rect_filled(
            thumb_rect,
            egui::CornerRadius::same(7),
            ui.visuals().faint_bg_color,
        );
        paint_playlist_or_mix_glyph(
            ui.painter(),
            thumb_rect.center(),
            (thumb_rect.height() * 0.30).clamp(14.0, 24.0),
            ui.visuals().weak_text_color(),
            is_mix,
        );
    }

    let badge_text = if is_mix {
        if link.video_count.trim().is_empty() {
            "Mix".to_owned()
        } else {
            format!("Mix · {}", link.video_count.trim())
        }
    } else if link.video_count.trim().is_empty() {
        tr!(phase6_playlist).to_owned()
    } else {
        link.video_count.trim().to_owned()
    };
    let gal =
        ui.painter()
            .layout_no_wrap(badge_text, egui::FontId::proportional(10.0), pal.badge_fg);
    let pad = vec2(5.0, 2.0);
    let pill_sz = gal.size() + pad * 2.0;
    let pill_rect = egui::Rect::from_min_size(
        egui::pos2(
            thumb_rect.right() - 4.0 - pill_sz.x,
            thumb_rect.bottom() - 4.0 - pill_sz.y,
        ),
        pill_sz,
    );
    ui.painter()
        .rect_filled(pill_rect, egui::CornerRadius::same(4), pal.badge_bg);
    ui.painter().galley(pill_rect.min + pad, gal, pal.badge_fg);

    let dots_rect = egui::Rect::from_min_size(
        egui::pos2(rect.max.x - 24.0, thumb_rect.top()),
        vec2(22.0, 22.0),
    );
    let dr = paint_dots_btn(
        ui,
        dots_rect,
        resp.id.with("wcol-dots"),
        &link.title,
        menu_open,
    );
    let dots_clicked = if dr.clicked() {
        open_search_link_menu(ui.ctx(), &link.target, dr.rect, None);
        true
    } else {
        false
    };

    let text_rect = egui::Rect::from_min_max(
        egui::pos2(thumb_rect.max.x + 10.0, thumb_rect.min.y),
        egui::pos2(
            (dots_rect.left() - 2.0).max(thumb_rect.max.x + 50.0),
            rect.max.y - 6.0,
        ),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    paint_clamped_title(
        &mut text_ui,
        &link.title,
        12.5,
        16.5,
        text_rect.width(),
        ui.visuals().text_color(),
    );
    if !link.owner.trim().is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(link.owner.trim())
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }
    let kind_lbl = if is_mix { "Mix" } else { "Playlist" };
    text_ui.add(
        egui::Label::new(
            RichText::new(kind_lbl)
                .size(11.0)
                .strong()
                .color(ui.visuals().weak_text_color()),
        )
        .truncate()
        .selectable(false),
    );

    if resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_search_link_menu(ui.ctx(), &link.target, rect, p);
        return;
    }
    if !dots_clicked && resp.clicked() {
        acts.push(UiAction::OpenRemote(link.target.clone()));
    }
}

fn paint_watch_channel_row(
    ui: &mut Ui,
    link: &DiscoveryLink,
    thumb_w: f32,
    thumb_h: f32,
    thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let row_w = ui.available_width().max(200.0);
    let av_sz = thumb_h.clamp(48.0, 64.0);
    let row_h = av_sz + 16.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &link.title));
    let menu_open = search_link_menu_open_for(ui.ctx(), &link.target);
    let hov_t = super::design::timed_bool(
        ui,
        resp.id.with("wch-hov"),
        resp.hovered() || resp.has_focus() || menu_open,
        0.14,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hov_t > 0.01 {
        let bg = ui.visuals().widgets.hovered.bg_fill.gamma_multiply(hov_t);
        let stroke_col = ui.visuals().window_stroke.color.gamma_multiply(hov_t);
        ui.painter().rect(
            rect,
            egui::CornerRadius::same(9),
            bg,
            Stroke::new(1.0, stroke_col),
            egui::StrokeKind::Inside,
        );
    }

    let av_center = egui::pos2(rect.min.x + 4.0 + thumb_w * 0.5, rect.center().y);
    let av_rect = egui::Rect::from_center_size(av_center, vec2(av_sz, av_sz));
    if !link.thumb_url.is_empty()
        && let Some(cache) = thumbs
    {
        cache.paint(ui, av_rect, &link.thumb_url, av_sz * 0.5);
    } else {
        super::design::paint_initials_avatar(ui, av_rect, &link.title);
    }

    let dots_rect = egui::Rect::from_min_size(
        egui::pos2(rect.max.x - 24.0, rect.center().y - 11.0),
        vec2(22.0, 22.0),
    );
    let dr = paint_dots_btn(
        ui,
        dots_rect,
        resp.id.with("wch-dots"),
        &link.title,
        menu_open,
    );
    let dots_clicked = if dr.clicked() {
        open_search_link_menu(ui.ctx(), &link.target, dr.rect, None);
        true
    } else {
        false
    };

    let text_rect = egui::Rect::from_min_max(
        egui::pos2(rect.min.x + 4.0 + thumb_w + 10.0, rect.min.y + 8.0),
        egui::pos2(
            (dots_rect.left() - 2.0).max(rect.min.x + thumb_w + 54.0),
            rect.max.y - 8.0,
        ),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    paint_clamped_title(
        &mut text_ui,
        &link.title,
        13.0,
        17.0,
        text_rect.width(),
        ui.visuals().text_color(),
    );
    if !link.owner.trim().is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(link.owner.trim())
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }
    text_ui.add(
        egui::Label::new(
            RichText::new("Channel")
                .size(11.0)
                .strong()
                .color(ui.visuals().weak_text_color()),
        )
        .truncate()
        .selectable(false),
    );

    if resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_search_link_menu(ui.ctx(), &link.target, rect, p);
        return;
    }
    if !dots_clicked && resp.clicked() {
        acts.push(UiAction::OpenRemote(link.target.clone()));
    }
}

fn draw_watch_short_tile(
    ui: &mut Ui,
    card: &VideoCard,
    card_w: f32,
    thumbs: Option<&mut ThumbCache>,
    acts: &mut Vec<UiAction>,
) {
    let thumb_h = (card_w * 1.5).round();
    let card_h = thumb_h + 7.0 + WATCH_SHORTS_META_H;
    let (card_rect, resp) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
    if !ui.is_rect_visible(card_rect) {
        return;
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &card.title));
    let menu_open = card_menu_open_for(ui.ctx(), "home", &card.id);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let thumb_rect = egui::Rect::from_min_size(card_rect.min, vec2(card_w, thumb_h));
    let mut painted = false;
    if !card.unavailable
        && let Some(cache) = thumbs
    {
        let candidates = shorts::shorts_thumb_candidates(&card.id, &card.thumbnail_url);
        let tex = cache.texture_hq(ui, &candidates).or_else(|| {
            (!card.thumbnail_url.is_empty())
                .then(|| cache.texture(ui, thumb_rect, &card.thumbnail_url))
                .flatten()
        });
        if let Some((tid, tex_size)) = tex {
            egui::Image::new(egui::load::SizedTexture::new(tid, thumb_rect.size()))
                .uv(shorts::cover_uv(tex_size, thumb_rect.size()))
                .corner_radius(egui::CornerRadius::same(WATCH_SHORTS_RADIUS as u8))
                .paint_at(ui, thumb_rect);
            painted = true;
        }
    }
    if !painted {
        ui.painter().rect_filled(
            thumb_rect,
            egui::CornerRadius::same(WATCH_SHORTS_RADIUS as u8),
            ui.visuals().faint_bg_color,
        );
    }
    let info_top = thumb_rect.bottom() + 7.0;
    let dots_rect = egui::Rect::from_min_size(
        egui::pos2(thumb_rect.right() - 22.0, info_top - 2.0),
        vec2(22.0, 22.0),
    );
    let dr = paint_dots_btn(
        ui,
        dots_rect,
        resp.id.with("wshort-dots"),
        &card.title,
        menu_open,
    );
    let dots_clicked = if dr.clicked() {
        open_card_menu(ui.ctx(), card, dr.rect, None, "home");
        true
    } else {
        false
    };
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(thumb_rect.left(), info_top),
        egui::pos2(
            (dots_rect.left() - 2.0).max(thumb_rect.left() + 36.0),
            card_rect.bottom(),
        ),
    );
    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
    text_ui.spacing_mut().item_spacing.y = 3.0;
    paint_clamped_title(
        &mut text_ui,
        &card.title,
        13.0,
        17.0,
        text_rect.width(),
        ui.visuals().text_color(),
    );
    if !card.meta.is_empty() {
        text_ui.add(
            egui::Label::new(
                RichText::new(&card.meta)
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            )
            .truncate()
            .selectable(false),
        );
    }
    if !card.unavailable && !card.id.is_empty() && resp.secondary_clicked() {
        let p = ui.input(|i| i.pointer.interact_pos());
        open_card_menu(ui.ctx(), card, card_rect, p, "home");
        return;
    }
    if !dots_clicked && !card.unavailable && resp.clicked() {
        acts.push(UiAction::OpenWatch(card.id.clone()));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_watch_shorts_shelf(
    ui: &mut Ui,
    shelf_idx: usize,
    title: &str,
    videos: &[&VideoCard],
    avail_w: f32,
    mut thumbs: Option<&mut ThumbCache>,
    pal: &HomePalette,
    acts: &mut Vec<UiAction>,
) {
    if videos.is_empty() {
        return;
    }
    let div_col = ui.visuals().window_stroke.color;
    ui.add_space(12.0);
    let top_rule = ui.allocate_exact_size(vec2(avail_w, 1.0), Sense::hover()).0;
    ui.painter().line_segment(
        [top_rule.left_center(), top_rule.right_center()],
        Stroke::new(1.0, div_col),
    );
    ui.add_space(10.0);

    let (visible, gap, card_w) = watch_shorts_shelf_metrics(avail_w);
    let content_w = videos.len() as f32 * card_w + videos.len().saturating_sub(1) as f32 * gap;
    let max_scroll = (content_w - avail_w).max(0.0);
    let overflow = max_scroll > 2.0;
    let scroll_key = videos
        .first()
        .map(|v| v.id.as_str())
        .unwrap_or(title)
        .to_owned();
    let scroll_id = egui::Id::unique(("watch-shorts-scroll-x", shelf_idx, scroll_key.clone()));
    let mut scroll_x = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(scroll_id))
        .unwrap_or(0.0)
        .clamp(0.0, max_scroll);
    let mut jumped_x: Option<f32> = None;

    ui.horizontal(|ui| {
        ui.set_width(avail_w);
        let (icon_rect, _) = ui.allocate_exact_size(
            vec2(HOME_SHORTS_ICON_SIZE, HOME_SHORTS_ICON_SIZE),
            Sense::hover(),
        );
        paint_shorts_brand_icon(ui.painter(), icon_rect);
        ui.add_space(4.0);
        let heading = if title.trim().is_empty() {
            "Shorts"
        } else {
            title
        };
        ui.label(
            RichText::new(heading)
                .size(16.0)
                .strong()
                .color(ui.visuals().text_color()),
        );
        if overflow {
            let show_left = scroll_x > 1.0;
            let show_right = scroll_x < max_scroll - 1.0;
            if show_left || show_right {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let step = (card_w + gap) * visible.saturating_sub(1).max(1) as f32;
                    if show_right {
                        let (rr, _) = ui.allocate_exact_size(
                            vec2(WATCH_ARROW_W, WATCH_ARROW_H),
                            Sense::hover(),
                        );
                        if paint_chevron_arrow(
                            ui,
                            egui::Id::unique(("watch-shorts-next", shelf_idx, scroll_key.clone())),
                            rr,
                            true,
                            "Next Shorts",
                            pal,
                        ) {
                            let target = (scroll_x + step).min(max_scroll);
                            scroll_x = target;
                            jumped_x = Some(target);
                        }
                    }
                    if show_left {
                        let (lr, _) = ui.allocate_exact_size(
                            vec2(WATCH_ARROW_W, WATCH_ARROW_H),
                            Sense::hover(),
                        );
                        if paint_chevron_arrow(
                            ui,
                            egui::Id::unique(("watch-shorts-prev", shelf_idx, scroll_key.clone())),
                            lr,
                            false,
                            "Previous Shorts",
                            pal,
                        ) {
                            let target = (scroll_x - step).max(0.0);
                            scroll_x = target;
                            jumped_x = Some(target);
                        }
                    }
                });
            }
        }
    });
    ui.add_space(10.0);

    let mut hscroll = egui::ScrollArea::horizontal()
        .id_salt(("watch-shorts-hscroll", shelf_idx, scroll_key))
        .max_width(avail_w)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(tx) = jumped_x {
        hscroll = hscroll.horizontal_scroll_offset(tx);
    }
    let out = hscroll.show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for card in videos {
                draw_watch_short_tile(ui, card, card_w, thumbs.as_deref_mut(), acts);
            }
        });
    });
    let final_x = jumped_x
        .unwrap_or(out.state.clamped_offset().x)
        .clamp(0.0, max_scroll);
    ui.ctx().data_mut(|d| d.insert_temp(scroll_id, final_x));

    ui.add_space(10.0);
    let bot_rule = ui.allocate_exact_size(vec2(avail_w, 1.0), Sense::hover()).0;
    ui.painter().line_segment(
        [bot_rule.left_center(), bot_rule.right_center()],
        Stroke::new(1.0, div_col),
    );
    ui.add_space(12.0);
}

#[allow(clippy::too_many_arguments)]
fn draw_watch_blocks(
    ui: &mut Ui,
    blocks: &[HomeBlock<'_>],
    shelf_counter: &mut usize,
    card_ctx: &CardViewCtx<'_>,
    thumb_w: f32,
    thumb_h: f32,
    avail_w: f32,
    pal: &HomePalette,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    ui.spacing_mut().item_spacing.y = 5.0;
    for block in blocks {
        match block {
            HomeBlock::Grid(items) => {
                for item in items {
                    match item {
                        HomeGridItem::Video(card) => {
                            if let Some(act) = paint_related_row(
                                ui,
                                card,
                                card_ctx,
                                Some(thumbs),
                                thumb_w,
                                thumb_h,
                                acts,
                            ) {
                                acts.push(act);
                            }
                        }
                        HomeGridItem::Playlist(link) => {
                            paint_watch_collection_row(
                                ui,
                                link,
                                false,
                                thumb_w,
                                thumb_h,
                                pal,
                                Some(thumbs),
                                acts,
                            );
                        }
                        HomeGridItem::Mix(link) => {
                            paint_watch_collection_row(
                                ui,
                                link,
                                true,
                                thumb_w,
                                thumb_h,
                                pal,
                                Some(thumbs),
                                acts,
                            );
                        }
                        HomeGridItem::Channel(link) => {
                            paint_watch_channel_row(ui, link, thumb_w, thumb_h, Some(thumbs), acts);
                        }
                    }
                }
            }
            HomeBlock::ShortsShelf { title, videos } => {
                let idx = *shelf_counter;
                *shelf_counter += 1;
                draw_watch_shorts_shelf(ui, idx, title, videos, avail_w, Some(thumbs), pal, acts);
            }
            HomeBlock::Shelf {
                title,
                blocks: inner,
            } => {
                if !title.trim().is_empty() {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(title.trim())
                            .size(15.0)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(4.0);
                }
                draw_watch_blocks(
                    ui,
                    inner,
                    shelf_counter,
                    card_ctx,
                    thumb_w,
                    thumb_h,
                    avail_w,
                    pal,
                    thumbs,
                    acts,
                );
            }
        }
    }
}

fn watch_below_grid_id() -> egui::Id {
    egui::Id::unique("watch-below-grid-morph")
}

/// Responsive Up Next grid metrics when stacked below comments (`!wide`):
/// starts at 3 columns and steps down `3 -> 2 -> 1` as window width shrinks.
pub(crate) fn watch_below_grid_metrics(avail_w: f32) -> (usize, f32) {
    let safe_w = avail_w.max(160.0);
    let cols = if safe_w >= 760.0 {
        3
    } else if safe_w >= 480.0 {
        2
    } else {
        1
    };
    let card_w = ((safe_w - HOME_GRID_GAP_X * (cols - 1) as f32) / cols as f32).max(160.0);
    (cols, card_w)
}

#[derive(Clone, Copy)]
struct WatchBelowGridMorphState {
    last_cols: usize,
    last_w: f32,
    from_cols: usize,
    from_w: f32,
    started_at: Option<f64>,
}

#[derive(Clone, Copy)]
struct WatchLayoutMorphState {
    last_side_by_side: bool,
    from_t: f32,
    target_t: f32,
    started_at: Option<f64>,
    last_right_w: f32,
    last_gap: f32,
    last_thumb_w: f32,
    last_thumb_h: f32,
}

fn watch_layout_morph_id() -> egui::Id {
    egui::Id::unique("watch-sidebar-layout-morph")
}

#[allow(clippy::too_many_arguments)]
fn draw_watch_below_grid_block(
    ui: &mut Ui,
    grid_idx: usize,
    items: &[HomeGridItem<'_>],
    avail_w: f32,
    card_ctx: &CardViewCtx<'_>,
    thumbs: &mut ThumbCache,
    pal: &HomePalette,
    acts: &mut Vec<UiAction>,
) {
    if items.is_empty() {
        return;
    }
    let (cols, card_w) = watch_below_grid_metrics(avail_w);
    let target_card_h = (card_w * 9.0 / 16.0).round() + HOME_CARD_TEXT_GAP + HOME_GRID_META_H;
    let total_rows = items.len().div_ceil(cols);
    let total_h =
        total_rows as f32 * target_card_h + total_rows.saturating_sub(1) as f32 * HOME_GRID_GAP_Y;

    let morph_id = watch_below_grid_id().with(grid_idx);
    let reduced_motion = ui.style().animation_time == 0.0;
    let now = ui.input(|i| i.time);
    let (from_cols, from_w, t) = ui.ctx().data_mut(|d| {
        let state = d.get_temp_mut_or_insert_with(morph_id, || WatchBelowGridMorphState {
            last_cols: cols,
            last_w: card_w,
            from_cols: cols,
            from_w: card_w,
            started_at: None,
        });
        if reduced_motion {
            state.last_cols = cols;
            state.last_w = card_w;
            state.from_cols = cols;
            state.from_w = card_w;
            state.started_at = None;
            return (cols, card_w, 1.0);
        }
        if cols != state.last_cols {
            let cur_w = state.started_at.map_or(state.last_w, |start| {
                let u = ((now - start) as f32 / super::design::MORPH_SECS).clamp(0.0, 1.0);
                let eased = super::design::smoothstep(u);
                state.from_w + (state.last_w - state.from_w) * eased
            });
            state.from_cols = state.last_cols;
            state.from_w = cur_w;
            state.last_cols = cols;
            state.last_w = card_w;
            state.started_at = Some(now);
        } else if state.started_at.is_none() {
            state.last_w = card_w;
        }
        if let Some(start) = state.started_at {
            let u = ((now - start) as f32 / super::design::MORPH_SECS).clamp(0.0, 1.0);
            if u >= 1.0 {
                state.started_at = None;
                state.last_w = card_w;
                (cols, card_w, 1.0)
            } else {
                (state.from_cols, state.from_w, super::design::smoothstep(u))
            }
        } else {
            (cols, card_w, 1.0)
        }
    });
    if t < 1.0 {
        let elapsed = (now
            - ui.ctx()
                .data(|d| {
                    d.get_temp::<WatchBelowGridMorphState>(morph_id)
                        .and_then(|s| s.started_at)
                })
                .unwrap_or(now)) as f32;
        let remaining = (super::design::MORPH_SECS - elapsed).max(0.001);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(
                (1.0_f32 / 60.0).min(remaining) as f64,
            ));
    }

    let (block_rect, _) = ui.allocate_exact_size(vec2(avail_w, total_h), Sense::hover());
    let origin = block_rect.min;
    let clip = ui.clip_rect().expand(80.0);
    let from_card_h = (from_w * 9.0 / 16.0).round() + HOME_CARD_TEXT_GAP + HOME_GRID_META_H;

    for (idx, item) in items.iter().enumerate() {
        let target_x = origin.x + (idx % cols) as f32 * (card_w + HOME_GRID_GAP_X);
        let target_y = origin.y + (idx / cols) as f32 * (target_card_h + HOME_GRID_GAP_Y);
        let (x, y, w) = if t < 1.0 {
            let from_x = origin.x + (idx % from_cols) as f32 * (from_w + HOME_GRID_GAP_X);
            let from_y = origin.y + (idx / from_cols) as f32 * (from_card_h + HOME_GRID_GAP_Y);
            (
                from_x + (target_x - from_x) * t,
                from_y + (target_y - from_y) * t,
                from_w + (card_w - from_w) * t,
            )
        } else {
            (target_x, target_y, card_w)
        };
        let h = (w * 9.0 / 16.0).round() + HOME_CARD_TEXT_GAP + HOME_GRID_META_H;
        let item_rect = egui::Rect::from_min_size(egui::pos2(x, y), vec2(w, h));
        if !clip.intersects(item_rect) {
            continue;
        }
        let mut cell = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(item_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        match item {
            HomeGridItem::Video(card) => {
                paint_home_video_card(&mut cell, card, card_ctx, Some(thumbs), w, acts);
            }
            HomeGridItem::Playlist(link) => {
                paint_home_collection_card(&mut cell, link, false, Some(thumbs), w, pal, acts);
            }
            HomeGridItem::Mix(link) => {
                paint_home_collection_card(&mut cell, link, true, Some(thumbs), w, pal, acts);
            }
            HomeGridItem::Channel(link) => {
                paint_home_channel_card(&mut cell, link, Some(thumbs), w, acts);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_watch_below_blocks(
    ui: &mut Ui,
    blocks: &[HomeBlock<'_>],
    grid_counter: &mut usize,
    shelf_counter: &mut usize,
    card_ctx: &CardViewCtx<'_>,
    avail_w: f32,
    pal: &HomePalette,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    for (idx, block) in blocks.iter().enumerate() {
        if idx > 0 {
            ui.add_space(HOME_STREAM_GAP);
        }
        match block {
            HomeBlock::Grid(items) => {
                let gidx = *grid_counter;
                *grid_counter += 1;
                draw_watch_below_grid_block(ui, gidx, items, avail_w, card_ctx, thumbs, pal, acts);
            }
            HomeBlock::ShortsShelf { title, videos } => {
                let sidx = *shelf_counter;
                *shelf_counter += 1;
                draw_home_shorts_shelf(ui, sidx, title, videos, avail_w, Some(thumbs), pal, acts);
            }
            HomeBlock::Shelf {
                title,
                blocks: inner,
            } => {
                if !title.trim().is_empty() {
                    ui.label(
                        RichText::new(title.trim())
                            .size(16.0)
                            .strong()
                            .color(ui.visuals().text_color()),
                    );
                    ui.add_space(10.0);
                }
                draw_watch_below_blocks(
                    ui,
                    inner,
                    grid_counter,
                    shelf_counter,
                    card_ctx,
                    avail_w,
                    pal,
                    thumbs,
                    acts,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_watch_related_feed(
    ui: &mut Ui,
    entries: &[FeedEntry],
    legacy_related: &[VideoCard],
    card_ctx: &CardViewCtx<'_>,
    loading: bool,
    thumb_override: Option<(f32, f32)>,
    as_grid: bool,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width().max(200.0);
    let pal = home_palette(ui);
    if as_grid {
        if !entries.is_empty() {
            let blocks = group_home_entries(entries);
            let mut grid_counter = 0usize;
            let mut shelf_counter = 0usize;
            draw_watch_below_blocks(
                ui,
                &blocks,
                &mut grid_counter,
                &mut shelf_counter,
                card_ctx,
                avail_w,
                &pal,
                thumbs,
                acts,
            );
        } else if !legacy_related.is_empty() {
            let items: Vec<HomeGridItem<'_>> =
                legacy_related.iter().map(HomeGridItem::Video).collect();
            draw_watch_below_grid_block(ui, 0, &items, avail_w, card_ctx, thumbs, &pal, acts);
        } else if loading {
            skeleton_related(ui, 8);
            return;
        }
    } else {
        let (thumb_w, thumb_h) = thumb_override.unwrap_or_else(|| watch_thumb_size(avail_w));
        if !entries.is_empty() {
            let blocks = group_home_entries(entries);
            let mut shelf_counter = 0usize;
            draw_watch_blocks(
                ui,
                &blocks,
                &mut shelf_counter,
                card_ctx,
                thumb_w,
                thumb_h,
                avail_w,
                &pal,
                thumbs,
                acts,
            );
        } else if !legacy_related.is_empty() {
            ui.spacing_mut().item_spacing.y = 5.0;
            for card in legacy_related {
                if let Some(act) =
                    paint_related_row(ui, card, card_ctx, Some(thumbs), thumb_w, thumb_h, acts)
                {
                    acts.push(act);
                }
            }
        } else if loading {
            skeleton_related(ui, 8);
            return;
        }
    }
    if loading {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new("Loading more recommendations...")
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            );
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    Download,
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
        WatchActionIcon::Download => {
            stroke_closed(&[(9.0, 2.25), (9.0, 11.25)]);
            stroke_closed(&[(5.25, 7.5), (9.0, 11.25), (12.75, 7.5)]);
            stroke_closed(&[(3.0, 12.0), (3.0, 15.75), (15.0, 15.75), (15.0, 12.0)]);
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
    watch_icon_action_btn_enabled(
        ui, icon, filled, count, a11y_label, pressed, min_w, corner, true, None,
    )
}

#[allow(clippy::too_many_arguments)]
fn watch_icon_action_btn_enabled(
    ui: &mut Ui,
    icon: WatchActionIcon,
    filled: bool,
    count: Option<&str>,
    a11y_label: &str,
    pressed: bool,
    min_w: f32,
    corner: egui::CornerRadius,
    enabled: bool,
    disabled_hint: Option<&str>,
) -> egui::Response {
    let icon_col = if !enabled {
        ui.visuals().weak_text_color()
    } else if pressed {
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
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 37.0), sense);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let hov = if enabled {
        super::design::timed_bool(
            ui,
            resp.id.with("hov"),
            resp.hovered() || resp.has_focus(),
            0.14,
        )
    } else {
        0.0
    };
    let base_fill = if pressed && enabled {
        ui.visuals().selection.bg_fill
    } else {
        ui.visuals().faint_bg_color
    };
    let hover_fill = if pressed && enabled {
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
    let stroke = if enabled && (resp.has_focus() || pressed) {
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
        egui::WidgetInfo::selected(
            egui::Role::Button,
            enabled,
            enabled && (pressed || filled),
            a11y_label,
        )
    });
    if !enabled && let Some(hint) = disabled_hint {
        return resp.on_hover_text(hint);
    }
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
    watch_pop_item_enabled(ui, label, checked, true, None)
}

pub(super) fn watch_pop_item_enabled(
    ui: &mut Ui,
    label: &str,
    checked: bool,
    enabled: bool,
    disabled_hint: Option<&str>,
) -> bool {
    let w = (ui.available_width() - 4.0).max(150.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), sense);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if enabled && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(6),
            ui.visuals().widgets.hovered.bg_fill,
        );
    }
    let text_color = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    ui.painter().text(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        text_color,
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
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, checked, label));
    if !enabled && let Some(hint) = disabled_hint {
        let _ = resp.on_hover_text(hint);
        return false;
    }
    enabled && resp.clicked()
}

fn watch_pop_item_icon(
    ui: &mut Ui,
    icon: WatchActionIcon,
    filled: bool,
    label: &str,
    checked: bool,
) -> bool {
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
    let color = ui.visuals().text_color();
    paint_watch_action_icon(
        ui.painter(),
        egui::pos2(rect.left() + 18.0, rect.center().y),
        icon,
        filled,
        color,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 33.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        color,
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
        if ui.visuals().dark_mode {
            egui::Color32::from_rgb(138, 210, 158)
        } else {
            egui::Color32::from_rgb(0x1E, 0x7E, 0x45)
        }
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
    let outside = super::design::scrolled_outside(ctx, popup_rect)
        || ctx.input(|i| {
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
    // Theater & responsive-width transition: morph the player width, divider,
    // right-hand Up Next rail, and below-comments grid on one shared 280 ms clock.
    let theater_phase = super::motion::phase(
        ui,
        theater_id.with("theater-anim"),
        theater,
        super::design::MORPH_SECS,
    );
    let theater_t = super::design::smoothstep(theater_phase);
    let metrics = watch_layout_metrics(full.width());
    let now = ui.input(|i| i.time);
    let reduced_motion = ui.style().animation_time == 0.0;
    let min_right_w = WATCH_RAIL_PAD_L + WATCH_THUMB_MIN_W + WATCH_META_RESERVE;
    let min_thumb_h = WATCH_THUMB_MIN_W * (9.0 / 16.0);
    let morph_id = watch_layout_morph_id();
    let (wide_t, rail_w_full, rail_gap_full, rail_thumb, layout_remaining) =
        ui.ctx().data_mut(|d| {
            let state = d.get_temp_mut_or_insert_with(morph_id, || WatchLayoutMorphState {
                last_side_by_side: metrics.side_by_side,
                from_t: f32::from(metrics.side_by_side),
                target_t: f32::from(metrics.side_by_side),
                started_at: None,
                last_right_w: if metrics.side_by_side {
                    metrics.right_w
                } else {
                    min_right_w
                },
                last_gap: WATCH_COL_GAP,
                last_thumb_w: if metrics.side_by_side {
                    metrics.thumb_w
                } else {
                    WATCH_THUMB_MIN_W
                },
                last_thumb_h: if metrics.side_by_side {
                    metrics.thumb_h
                } else {
                    min_thumb_h
                },
            });
            if metrics.side_by_side {
                state.last_right_w = metrics.right_w;
                state.last_gap = metrics.gap;
                state.last_thumb_w = metrics.thumb_w;
                state.last_thumb_h = metrics.thumb_h;
            }
            let cur_t = state.started_at.map_or(state.target_t, |start| {
                let u = ((now - start) as f32 / super::design::MORPH_SECS).clamp(0.0, 1.0);
                let eased = super::design::smoothstep(u);
                state.from_t + (state.target_t - state.from_t) * eased
            });
            if reduced_motion {
                let target = f32::from(metrics.side_by_side);
                state.last_side_by_side = metrics.side_by_side;
                state.from_t = target;
                state.target_t = target;
                state.started_at = None;
                return (
                    target,
                    state.last_right_w,
                    state.last_gap,
                    (state.last_thumb_w, state.last_thumb_h),
                    None,
                );
            }
            if metrics.side_by_side != state.last_side_by_side {
                state.last_side_by_side = metrics.side_by_side;
                state.from_t = cur_t;
                state.target_t = f32::from(metrics.side_by_side);
                state.started_at = Some(now);
            }
            let (out_t, rem) = if let Some(start) = state.started_at {
                let elapsed = (now - start) as f32;
                let u = (elapsed / super::design::MORPH_SECS).clamp(0.0, 1.0);
                if u >= 1.0 {
                    state.started_at = None;
                    (state.target_t, None)
                } else {
                    let eased = super::design::smoothstep(u);
                    (
                        state.from_t + (state.target_t - state.from_t) * eased,
                        Some((super::design::MORPH_SECS - elapsed).max(0.001)),
                    )
                }
            } else {
                (state.target_t, None)
            };
            (
                out_t,
                state.last_right_w,
                state.last_gap,
                (state.last_thumb_w, state.last_thumb_h),
                rem,
            )
        });
    if let Some(remaining) = layout_remaining {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(
                (1.0_f32 / 60.0).min(remaining) as f64,
            ));
    }

    let layout_factor = (1.0 - theater_t) * wide_t;
    let wide_geom = layout_factor > 0.01;
    let wide = layout_factor > 0.5;
    let rail_alpha = super::design::smoothstep(((wide_t - 0.15) / 0.85).clamp(0.0, 1.0))
        * (1.0 - super::motion::metadata(theater_phase));
    let below_alpha = super::design::smoothstep(((0.70 - layout_factor) / 0.70).clamp(0.0, 1.0));
    let below_slide_y = (1.0 - below_alpha) * 20.0;

    let mut right_rect = None;
    let main_rect = if wide_geom {
        let gap = rail_gap_full * layout_factor;
        let visible_rail_w = rail_w_full * layout_factor;
        let target_block_w = if metrics.side_by_side {
            metrics.total_w
        } else {
            full.width()
        };
        let block_w = target_block_w * layout_factor + full.width() * (1.0 - layout_factor);
        let origin_x = full.min.x + ((full.width() - block_w) * 0.5).max(0.0);
        let left_w = (block_w - visible_rail_w - gap).max(160.0);
        let left = egui::Rect::from_min_size(
            egui::pos2(origin_x, full.min.y),
            vec2(left_w, full.height()),
        );
        // Keep the exiting/entering rail at its true width and clip to `full` so
        // cards and labels slide smoothly without horizontal text squishing.
        let right = egui::Rect::from_min_size(
            egui::pos2(left.max.x + gap, full.min.y),
            vec2(rail_w_full, full.height()),
        );
        if rail_alpha > 0.01 {
            ui.painter().vline(
                left.max.x + gap * 0.5,
                full.y_range(),
                Stroke::new(
                    1.0,
                    ui.visuals().window_stroke.color.gamma_multiply(rail_alpha),
                ),
            );
        }
        right_rect = Some((right, rail_alpha, rail_thumb));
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
    let mut pop_anchors: [Option<egui::Rect>; 3] = [None, None, None];
    let comments_collapsible = !wide;
    let prev_collapsible_id = egui::Id::unique("watch-comments-prev-collapsible");
    let comments_open_id = egui::Id::unique("watch-comments-section-open");
    let prev_collapsible = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(prev_collapsible_id))
        .unwrap_or(false);
    let mut comments_section_expanded = if comments_collapsible {
        if !prev_collapsible {
            false
        } else {
            ui.ctx()
                .data(|d| d.get_temp::<bool>(comments_open_id))
                .unwrap_or(false)
        }
    } else {
        true
    };
    ui.ctx().data_mut(|d| {
        d.insert_temp(prev_collapsible_id, comments_collapsible);
        d.insert_temp(
            watch_comments_collapsed_id(),
            comments_collapsible && !comments_section_expanded,
        );
    });
    let mut comments_bottom_y: Option<f32> = None;
    let mut comments_vid: Option<String> = None;
    let mut related_token_main: Option<String> = None;
    let mut related_vid_main: Option<String> = None;

    let main_scroll = egui::ScrollArea::vertical()
        .id_salt("watch-main-scroll")
        .show(&mut main_ui, |ui| {
            let avail_w = (ui.available_width() - WATCH_MAIN_PAD_R).max(160.0);
            let player_w = if layout_factor >= 1.0 {
                metrics.player_w.min(avail_w)
            } else {
                avail_w
            };
            let (aspect_w, aspect_h) = if props.tex_id.is_some()
                && (props.status.width <= 0 || props.status.height <= 0)
                && let Some((rw, rh)) = props.fx.as_ref().and_then(|f| f.retained_size)
            {
                (rw, rh)
            } else {
                (props.status.width, props.status.height)
            };
            // The cap must move with the rail, including on reversal when the
            // destination mode has changed but the panel is still in flight.
            let max_h=(ui.ctx().content_rect().height()-210.0).clamp(320.0,760.0);
            let regular_h=watch_stage_height(player_w,f32::MAX,aspect_w,aspect_h);
            let theater_h=watch_stage_height(player_w,max_h,aspect_w,aspect_h);
            let player_h=egui::lerp(regular_h..=theater_h,theater_t);
            let bar_h = if player_w < 760.0 { 112.0 } else { 78.0 };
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
                vec2(player_w, player_h),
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

            super::motion::mark_metadata(ui);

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
                let title_sz = (player_w * 0.026).clamp(20.0, 25.0);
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
                let draw_download = |ui: &mut Ui, pop_anchors: &mut [Option<egui::Rect>; 3]| {
                    // D4B.1: eligibility keys on the broadcast classification
                    // (archived broadcasts are finite media); the separate
                    // authorization/private checks below are unchanged.
                    let dl_eligible = matches!(
                        w.streams.broadcast_kind(),
                        crate::api::BroadcastKind::Finite | crate::api::BroadcastKind::ArchivedLive
                    ) && (!w.streams.videos.is_empty() || !w.streams.audios.is_empty());
                    let dl_authorized =
                        super::downloads::is_download_source_authorized(props.download_authorized);
                    let dl_enabled = dl_eligible && dl_authorized && !props.download_private;
                    let dl_hint = if !dl_eligible {
                        "Live streams cannot be downloaded."
                    } else if props.download_private {
                        "Downloads are disabled during private sessions."
                    } else {
                        super::downloads::DOWNLOAD_AUTH_BLOCKER_NOTE
                    };
                    let mut dl_resp = watch_icon_action_btn_enabled(
                        ui,
                        WatchActionIcon::Download,
                        false,
                        None,
                        "Download",
                        false,
                        37.0,
                        egui::CornerRadius::same(9),
                        dl_enabled,
                        (!dl_enabled).then_some(dl_hint),
                    );
                    if dl_enabled {
                        dl_resp = dl_resp.on_hover_text("Download");
                    }
                    pop_anchors[1] = Some(dl_resp.rect);
                    if dl_enabled && dl_resp.clicked() {
                        super::downloads::open_download_dialog(
                            ui.ctx(),
                            super::downloads::DownloadDialogInit {
                                video_id: w.streams.video_id.clone(),
                                title: d.title.clone(),
                                channel_name: d.channel.clone(),
                                thumb_url: watch_thumb_candidates(&w.streams.video_id, "")
                                    .into_iter()
                                    .next()
                                    .unwrap_or_default(),
                                initial_options: crate::downloads::download_options(&w.streams),
                                source_authorized: props.download_authorized,
                                remembered_external_dir: props.downloads_external_dir.clone(),
                            },
                        );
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
                            draw_download(ui, &mut pop_anchors);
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
                        draw_download(ui, &mut pop_anchors);
                        draw_more(ui, &mut pop_anchors);
                    });
                }

                // Upcoming / Live Chat / Undo Sponsor Skip row (only when applicable).
                // The interactive LIVE indicator lives inside the player control overlay.
                let show_status_row =
                    d.is_upcoming || props.has_live_chat || props.can_undo_sponsor;
                if show_status_row {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if d.is_upcoming {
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
                        WatchMetaPop::Save | WatchMetaPop::More => pop_anchors[2],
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
                                    if let Some(ap) = props.account_playlists {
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
                                        super::account_library::draw_account_playlist_pop_items(
                                            ui,
                                            ap,
                                            &w.streams.video_id,
                                            acts,
                                            close,
                                        );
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
                                    let saved_any = props.library_flags.in_watch_later
                                        || props.library_flags.in_favorites;
                                    if watch_pop_item_icon(
                                        ui,
                                        WatchActionIcon::Bookmark,
                                        saved_any,
                                        if saved_any { "Saved" } else { "Save" },
                                        saved_any,
                                    ) {
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(
                                                watch_meta_pop_id(),
                                                WatchMetaPopState {
                                                    open: WatchMetaPop::Save,
                                                    opened_at: now,
                                                },
                                            );
                                        });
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
                comments_vid = Some(w.streams.video_id.clone());
                comments_bottom_y = watch_comments_section(
                    ui,
                    props.comments,
                    &d.comment_sorts,
                    props.expanded_comments,
                    props.loading_comments,
                    comment_heights,
                    props.replies.as_ref(),
                    thumbs,
                    comments_collapsible,
                    &mut comments_section_expanded,
                    acts,
                );
                let has_below_related = !d.related_entries.is_empty()
                    || !visible_related.is_empty()
                    || props.loading_related;
                if !wide && has_below_related {
                    related_vid_main = Some(w.streams.video_id.clone());
                    related_token_main = d.related_token.clone();
                    ui.scope(|ui| {
                        if below_alpha < 1.0 {
                            ui.multiply_opacity(below_alpha);
                        }
                        ui.add_space(20.0 + below_slide_y);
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
                        draw_watch_related_feed(
                            ui,
                            &d.related_entries,
                            visible_related,
                            card_ctx,
                            props.loading_related,
                            None,
                            true,
                            thumbs,
                            acts,
                        );
                    });
                }
            }
        });

    if wide {
        // Clear narrow-grid column morph state when returning to side-by-side layout.
        ui.ctx().data_mut(|d| {
            d.remove::<WatchBelowGridMorphState>(watch_below_grid_id().with(0usize));
        });
    }

    ui.ctx().data_mut(|d| {
        d.insert_temp(comments_open_id, comments_section_expanded);
        d.insert_temp(
            watch_comments_collapsed_id(),
            comments_collapsible && !comments_section_expanded,
        );
    });

    // Infinite scroll for top-level comments: only when expanded, within 120px of bottom.
    if let Some(vid) = comments_vid.as_deref() {
        let is_open = !comments_collapsible || comments_section_expanded;
        let comments_token = props.comments_token.filter(|_| props.has_more_comments);
        let near_comments_end = if !is_open {
            false
        } else if props.comments.is_empty() && props.has_more_comments {
            true
        } else if let Some(bot_y) = comments_bottom_y {
            let visible_bot = main_scroll.inner_rect.min.y
                + main_scroll.state.clamped_offset().y
                + main_scroll.inner_rect.height();
            bot_y - visible_bot <= WATCH_AUTO_LOAD_PX
        } else {
            false
        };
        if should_auto_load_token(
            ui.ctx(),
            egui::Id::unique("watch-auto-comments-tok"),
            vid,
            comments_token,
            props.loading_comments,
            near_comments_end,
        ) {
            acts.push(UiAction::LoadMoreComments);
        }
    }

    // Infinite scroll for recommendations when displayed below the player (`!wide`).
    if let Some(vid) = related_vid_main.as_deref() {
        let rem = (main_scroll.content_size.y
            - (main_scroll.state.clamped_offset().y + main_scroll.inner_rect.height()))
        .max(0.0);
        if should_auto_load_token(
            ui.ctx(),
            egui::Id::unique("watch-auto-related-tok"),
            vid,
            related_token_main.as_deref(),
            props.loading_related,
            rem <= WATCH_AUTO_LOAD_PX,
        ) {
            acts.push(UiAction::LoadMoreRelated);
        }
    }

    if let Some((right, rail_alpha, rail_thumb)) = right_rect {
        let mut right_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(right)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        right_ui.set_clip_rect(right.intersect(full));
        if rail_alpha < 1.0 {
            right_ui.set_opacity(rail_alpha);
        }
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: WATCH_RAIL_PAD_L as i8,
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
                    let rail_scroll = egui::ScrollArea::vertical()
                        .id_salt("watch-related-scroll")
                        .show(ui, |ui| {
                            draw_watch_related_feed(
                                ui,
                                &w.details.related_entries,
                                visible_related,
                                card_ctx,
                                props.loading_related,
                                Some(rail_thumb),
                                false,
                                thumbs,
                                acts,
                            );
                        });
                    let rem = (rail_scroll.content_size.y
                        - (rail_scroll.state.clamped_offset().y + rail_scroll.inner_rect.height()))
                    .max(0.0);
                    if should_auto_load_token(
                        ui.ctx(),
                        egui::Id::unique("watch-auto-related-tok"),
                        &w.streams.video_id,
                        w.details.related_token.as_deref(),
                        props.loading_related,
                        rem <= WATCH_AUTO_LOAD_PX,
                    ) {
                        acts.push(UiAction::LoadMoreRelated);
                    }
                } else if props.loading_watch || props.loading_related {
                    skeleton_related(ui, 8);
                }
            });
    }
    draw_card_action_menu(ui.ctx(), "home", card_ctx, acts);
    draw_search_link_menu(ui.ctx(), acts);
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
    fn watch_download_icon_and_disabled_state() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(400.0, 200.0),
            )),
            ..Default::default()
        };
        let mut dl_rect = egui::Rect::NOTHING;
        let mut clicked = false;
        let mut out = ctx.run_ui(raw.clone(), |ui| {
            let r = watch_icon_action_btn_enabled(
                ui,
                WatchActionIcon::Download,
                false,
                None,
                "Download",
                false,
                37.0,
                egui::CornerRadius::same(9),
                false,
                Some("Live streams cannot be downloaded."),
            );
            dl_rect = r.rect;
            clicked = r.clicked();
        });
        out.textures_delta.clear();
        assert!((dl_rect.width() - 37.0).abs() < 0.01);
        assert!(!clicked);
        let disabled_node = out.platform_output.accesskit_update.as_ref().and_then(|u| {
            u.nodes
                .iter()
                .find(|(_, n)| n.label() == Some("Download"))
                .map(|(_, n)| n.is_disabled())
        });
        assert_eq!(disabled_node, Some(true));

        let center = dl_rect.center();
        let click_raw = egui::RawInput {
            screen_rect: raw.screen_rect,
            events: vec![
                egui::Event::PointerMoved(center),
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut out2 = ctx.run_ui(click_raw, |ui| {
            let r = watch_icon_action_btn_enabled(
                ui,
                WatchActionIcon::Download,
                false,
                None,
                "Download",
                false,
                37.0,
                egui::CornerRadius::same(9),
                false,
                Some("Live streams cannot be downloaded."),
            );
            clicked = r.clicked();
        });
        out2.textures_delta.clear();
        assert!(!clicked, "disabled Download button must ignore clicks");
    }

    #[test]
    fn watch_more_save_item_switches_popover_without_closing() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let anchor = egui::Rect::from_min_size(egui::pos2(260.0, 20.0), vec2(37.0, 37.0));
        let st = WatchMetaPopState {
            open: WatchMetaPop::More,
            opened_at: 0.0,
        };
        ctx.data_mut(|d| d.insert_temp(watch_meta_pop_id(), st));
        let frame_input = |time: f64, events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(400.0, 300.0),
            )),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(frame_input(1.0, Vec::new()), |ui| {
            let _ = ui;
            draw_watch_meta_popover(&ctx, anchor, st, 1.0, |ui, _close| {
                let _ = watch_pop_item_icon(ui, WatchActionIcon::Bookmark, false, "Save", false);
            });
        });
        out.textures_delta.clear();
        // Settle egui::Area position and AccessKit tree on frame 2 before reading bounds.
        let mut out = ctx.run_ui(frame_input(1.02, Vec::new()), |ui| {
            let _ = ui;
            draw_watch_meta_popover(&ctx, anchor, st, 1.02, |ui, _close| {
                let _ = watch_pop_item_icon(ui, WatchActionIcon::Bookmark, false, "Save", false);
            });
        });
        out.textures_delta.clear();
        let save_center = out
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes
                    .iter()
                    .find(|(_, n)| n.label() == Some("Save"))
                    .and_then(|(_, n)| n.bounds())
                    .map(|b| egui::pos2(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32))
            })
            .expect("Save menu item bounds");

        let mut out_press = ctx.run_ui(
            frame_input(
                1.04,
                vec![
                    egui::Event::PointerMoved(save_center),
                    egui::Event::PointerButton {
                        pos: save_center,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ),
            |ui| {
                let _ = ui;
                draw_watch_meta_popover(&ctx, anchor, st, 1.04, |ui, _close| {
                    let _ =
                        watch_pop_item_icon(ui, WatchActionIcon::Bookmark, false, "Save", false);
                });
            },
        );
        out_press.textures_delta.clear();
        let mut out2 = ctx.run_ui(
            frame_input(
                1.06,
                vec![egui::Event::PointerButton {
                    pos: save_center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            ),
            |ui| {
                let _ = ui;
                draw_watch_meta_popover(&ctx, anchor, st, 1.06, |ui, _close| {
                    if watch_pop_item_icon(ui, WatchActionIcon::Bookmark, false, "Save", false) {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                watch_meta_pop_id(),
                                WatchMetaPopState {
                                    open: WatchMetaPop::Save,
                                    opened_at: 1.06,
                                },
                            );
                        });
                    }
                });
            },
        );
        out2.textures_delta.clear();
        let next = ctx.data(|d| d.get_temp::<WatchMetaPopState>(watch_meta_pop_id()));
        assert_eq!(next.map(|s| s.open), Some(WatchMetaPop::Save));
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

    #[test]
    fn fp45d11a2d_watch_shorts_shelf_metrics_match_breakpoints() {
        assert_eq!(watch_shorts_shelf_metrics(200.0).0, 1);
        assert_eq!(watch_shorts_shelf_metrics(348.0).0, 2);
        assert_eq!(watch_shorts_shelf_metrics(286.0).0, 2);
        assert_eq!(watch_shorts_shelf_metrics(500.0).0, 3);
        assert_eq!(watch_shorts_shelf_metrics(700.0).0, 4);
        assert_eq!(watch_shorts_shelf_metrics(900.0).0, 5);
        let (vis, gap, card_w) = watch_shorts_shelf_metrics(348.0);
        assert_eq!(vis, 2);
        assert!((gap - 10.0).abs() < 0.01);
        assert!(card_w > 150.0 && card_w < 175.0);
    }

    #[test]
    fn fp45d11a2d_watch_mixed_related_renders_all_types_and_routes() {
        use crate::api::{DiscoveryLink, RemoteTarget, ShortsShelf};

        fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::Shape::Vec(vs) => {
                    for v in vs {
                        collect_texts(v, out);
                    }
                }
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let card_ctx = CardViewCtx::default();
        let entries = vec![
            FeedEntry::Video(VideoCard {
                id: "vid1".into(),
                title: "Normal Video".into(),
                channel: "Creator".into(),
                meta: "10K views".into(),
                duration: "4:12".into(),
                ..Default::default()
            }),
            FeedEntry::Live(VideoCard {
                id: "live1".into(),
                title: "Live Stream".into(),
                is_live: true,
                ..Default::default()
            }),
            FeedEntry::ShortsShelf(ShortsShelf {
                title: "Trending Shorts".into(),
                videos: vec![
                    VideoCard {
                        id: "sh1".into(),
                        title: "Short One".into(),
                        is_short: true,
                        ..Default::default()
                    },
                    VideoCard {
                        id: "sh2".into(),
                        title: "Short Two".into(),
                        is_short: true,
                        ..Default::default()
                    },
                    VideoCard {
                        id: "sh3".into(),
                        title: "Short Three".into(),
                        is_short: true,
                        ..Default::default()
                    },
                ],
            }),
            FeedEntry::Playlist(DiscoveryLink {
                title: "Chill Mix List".into(),
                owner: "Channel A".into(),
                video_count: "12 videos".into(),
                thumb_url: String::new(),
                target: RemoteTarget::Playlist("PL123".into()),
            }),
            FeedEntry::Mix(DiscoveryLink {
                title: "My Radio Mix".into(),
                owner: String::new(),
                video_count: String::new(),
                thumb_url: String::new(),
                target: RemoteTarget::Playlist("RD123".into()),
            }),
            FeedEntry::Channel(DiscoveryLink {
                title: "Cool Channel".into(),
                owner: "50K subscribers".into(),
                video_count: String::new(),
                thumb_url: String::new(),
                target: RemoteTarget::Channel("UC123".into()),
            }),
            FeedEntry::Shelf(crate::api::FeedShelf {
                title: "From This Series".into(),
                entries: vec![FeedEntry::Video(VideoCard {
                    id: "vid2".into(),
                    title: "Series Episode 2".into(),
                    ..Default::default()
                })],
            }),
        ];
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(348.0, 1400.0),
                )),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| {
                draw_watch_related_feed(
                    ui,
                    &entries,
                    &[],
                    &card_ctx,
                    false,
                    None,
                    false,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out.textures_delta.clear();
        let mut texts = Vec::new();
        for cs in &out.shapes {
            collect_texts(&cs.shape, &mut texts);
        }
        let joined = texts.join("\n");
        for expected in [
            "Normal Video",
            "Live Stream",
            "LIVE",
            "Trending Shorts",
            "Short One",
            "Short Two",
            "Chill Mix List",
            "Playlist",
            "My Radio Mix",
            "Mix",
            "Cool Channel",
            "Channel",
            "From This Series",
            "Series Episode 2",
        ] {
            assert!(
                joined.contains(expected),
                "missing expected text {expected:?} in Watch mixed feed:\n{joined}"
            );
        }
        assert!(!joined.contains("Load more"));
    }

    #[test]
    fn fp45d11a2d_collapsible_comments_toggle_and_auto_load_guard() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let comments = vec![Comment {
            id: "c1".into(),
            author: "Alice".into(),
            text: "Great video!".into(),
            ..Default::default()
        }];
        let expanded_ids = HashSet::new();
        let mut heights = Vec::new();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let mut acts = Vec::new();
        let mut open = false;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(600.0, 400.0),
                )),
                time: Some(0.0),
                ..Default::default()
            },
            |ui| {
                let bot = watch_comments_section(
                    ui,
                    &comments,
                    &[],
                    &expanded_ids,
                    false,
                    &mut heights,
                    None,
                    &mut thumbs,
                    true,
                    &mut open,
                    &mut acts,
                );
                assert!(bot.is_none(), "collapsed comments must not report bottom Y");
            },
        );
        out.textures_delta.clear();
        let hdr_center = out
            .platform_output
            .accesskit_update
            .as_ref()
            .and_then(|u| {
                u.nodes.iter().find_map(|(_, n)| {
                    (n.label() == Some("Comments"))
                        .then_some(n.bounds()?)
                        .map(|b| {
                            egui::pos2(
                                (b.x0 as f32 + b.x1 as f32) * 0.5,
                                (b.y0 as f32 + b.y1 as f32) * 0.5,
                            )
                        })
                })
            })
            .expect("comments header button missing");
        let events = vec![
            egui::Event::PointerMoved(hdr_center),
            egui::Event::PointerButton {
                pos: hdr_center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos: hdr_center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(600.0, 400.0),
                )),
                time: Some(0.1),
                events,
                ..Default::default()
            },
            |ui| {
                let bot = watch_comments_section(
                    ui,
                    &comments,
                    &[],
                    &expanded_ids,
                    false,
                    &mut heights,
                    None,
                    &mut thumbs,
                    true,
                    &mut open,
                    &mut acts,
                );
                assert!(bot.is_some(), "expanded comments must report bottom Y");
            },
        );
        out2.textures_delta.clear();
        assert!(open);

        let key = egui::Id::unique("fp45d11a2d-tok-guard");
        assert!(!should_auto_load_token(
            &ctx,
            key,
            "v1",
            Some("tok1"),
            false,
            false
        ));
        assert!(!should_auto_load_token(
            &ctx,
            key,
            "v1",
            Some("tok1"),
            true,
            true
        ));
        assert!(should_auto_load_token(
            &ctx,
            key,
            "v1",
            Some("tok1"),
            false,
            true
        ));
        assert!(!should_auto_load_token(
            &ctx,
            key,
            "v1",
            Some("tok1"),
            false,
            true
        ));
        assert!(should_auto_load_token(
            &ctx,
            key,
            "v1",
            Some("tok2"),
            false,
            true
        ));
        assert!(should_auto_load_token(
            &ctx,
            key,
            "v2",
            Some("tok2"),
            false,
            true
        ));
        assert!(!should_auto_load_token(&ctx, key, "v2", None, false, true));
    }

    #[test]
    fn fp45d11a2d_watch_layout_metrics_proportional_and_narrow_fallback() {
        let min = watch_layout_metrics(WATCH_SIDE_BY_SIDE_MIN_W);
        assert!(min.side_by_side);
        assert!((min.t - 0.0).abs() < 1e-5);
        assert!((min.player_w - 652.0).abs() < 1e-3);
        assert!((min.thumb_w - 200.0).abs() < 1e-3);
        assert!((min.thumb_h - 112.5).abs() < 1e-3);
        assert!((min.total_w - WATCH_SIDE_BY_SIDE_MIN_W).abs() < 1e-3);

        let max = watch_layout_metrics(WATCH_SIDE_BY_SIDE_MAX_W);
        assert!(max.side_by_side);
        assert!((max.t - 1.0).abs() < 1e-5);
        assert!((max.player_w - 1337.0).abs() < 1e-3);
        assert!((max.thumb_w - 324.844).abs() < 1e-3);
        assert!((max.thumb_h - 324.844 * 9.0 / 16.0).abs() < 1e-3);
        assert!((max.total_w - WATCH_SIDE_BY_SIDE_MAX_W).abs() < 1e-3);

        let over = watch_layout_metrics(2560.0);
        assert!(over.side_by_side);
        assert!((over.t - 1.0).abs() < 1e-5);
        assert!((over.player_w - 1337.0).abs() < 1e-3);
        assert!((over.thumb_w - 324.844).abs() < 1e-3);
        assert!(over.total_w < 2560.0);

        let mid_w = (WATCH_SIDE_BY_SIDE_MIN_W + WATCH_SIDE_BY_SIDE_MAX_W) * 0.5;
        let mid = watch_layout_metrics(mid_w);
        assert!(mid.side_by_side);
        assert!((mid.t - 0.5).abs() < 1e-4);
        assert!((mid.player_w - (652.0 + 1337.0) * 0.5).abs() < 0.01);
        assert!((mid.thumb_w - (200.0 + 324.844) * 0.5).abs() < 0.01);
        assert!((mid.thumb_w / mid.thumb_h - 16.0 / 9.0).abs() < 1e-4);

        let mut prev = min;
        for step in 1..=20 {
            let w = WATCH_SIDE_BY_SIDE_MIN_W
                + (WATCH_SIDE_BY_SIDE_MAX_W - WATCH_SIDE_BY_SIDE_MIN_W) * (step as f32 / 20.0);
            let cur = watch_layout_metrics(w);
            assert!(cur.side_by_side);
            assert!(
                cur.t >= prev.t && cur.player_w >= prev.player_w && cur.thumb_w >= prev.thumb_w
            );
            assert!((cur.total_w - w).abs() < 1e-2);
            prev = cur;
        }

        let below = watch_layout_metrics(WATCH_SIDE_BY_SIDE_MIN_W - 1.0);
        assert!(!below.side_by_side);
        let narrow = watch_layout_metrics(500.0);
        assert!(!narrow.side_by_side);
        assert!((narrow.player_w - 492.0).abs() < 1e-3);
        assert!(narrow.player_w < 652.0);
    }

    #[test]
    fn fp45d11a2d_watch_page_responsive_stage_height_independent_and_drawer_safe() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let empty_set = HashSet::new();
        let net = NetTelemetry::default();
        let card_ctx = CardViewCtx::default();

        let mut run = |screen: Vec2, vw: i64, vh: i64| -> (egui::Rect, bool) {
            let status = PlaybackStatus {
                phase: PlaybackPhase::Playing,
                width: vw,
                height: vh,
                duration: 120.0,
                ..Default::default()
            };
            let props = WatchPageProps {
                tex_id: Some(egui::TextureId::User(7)),
                fx: None,
                active_video_id: Some("vid1"),
                watch: None,
                loading_watch: false,
                loading_related: false,
                can_undo_sponsor: false,
                library_flags: VideoLibraryFlags::default(),
                playlists: &[],
                watched_ids: &empty_set,
                signed_in: false,
                account_liked: None,
                account_subscribed: None,
                account_playlists: None,
                download_private: false,
                download_authorized: None,
                downloads_external_dir: String::new(),
                offline_notice: None,
                queue_pos: None,
                queue_len: 0,
                comments: &[],
                expanded_comments: &empty_set,
                replies: None,
                loading_comments: false,
                has_more_comments: false,
                comments_token: None,
                caption_cues: &[],
                caption_track: None,
                caption_tlang: None,
                sub_font_scale: 1.0,
                sub_bottom_margin: 20.0,
                sub_bg_alpha: 205,
                sponsor_skip: false,
                sponsor_segments: &[],
                sb_categories: "",
                sb_channel_excluded: false,
                sponsor_note: None,
                ryd_enabled: false,
                ryd_votes: None,
                dearrow_enabled: false,
                dearrow_info: None,
                dearrow_show_original: false,
                live_chat_open: false,
                live_chat_messages: &[],
                has_live_chat: false,
                quality: QualityMode::Auto,
                audio_lang: None,
                status: &status,
                render_fps: 0.0,
                ui_fps: 60.0,
                cpu_gl_ms: 0.0,
                gpu_gl_ms: None,
                stream_summary: "",
                video_bitrate: 0,
                audio_bitrate: 0,
                dynamic_range: DynamicRange::Sdr,
                bit_depth: 8,
                volume: 100.0,
                speed: 1.0,
                loudnorm: false,
                autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
                repeat_mode: RepeatMode::Off,
                tone_mapping: ToneMapping::Hable,
                safe_mode: false,
                interpolation: false,
                audio_devices: &[],
                selected_audio_device: "auto",
                show_stats: false,
                buffer_profile: BufferProfile::Balanced,
                power_mode: PowerMode::Balanced,
                video_variants: &[],
                playing_tier: 0,
                audio_tracks: &[],
                net: &net,
                abr_note: None,
                recovery_attempts: 0,
                status_note: None,
                pip_open: false,
                audio_only: false,
                always_on_top: false,
                scroll_wheel_volume: true,
            };
            let mut show_full_desc = false;
            let mut comment_heights = Vec::new();
            let mut video_size_px = [0, 0];
            let mut acts = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, screen)),
                    time: Some(1.0),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ui, |ui| {
                            watch_page(
                                ui,
                                &props,
                                &[],
                                &card_ctx,
                                &mut show_full_desc,
                                &mut comment_heights,
                                &mut video_size_px,
                                &mut thumbs,
                                &mut acts,
                            );
                        });
                },
            );
            out.textures_delta.clear();
            let rect = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("last-watch-stage-rect")))
                .expect("stage rect missing");
            let collapsed = ctx
                .data(|d| d.get_temp::<bool>(watch_comments_collapsed_id()))
                .unwrap_or(false);
            (rect, collapsed)
        };

        let expected_1400 = watch_layout_metrics(1400.0);
        let (short_rect, short_col) = run(vec2(1400.0, 500.0), 1920, 1080);
        let (tall_rect, tall_col) = run(vec2(1400.0, 1200.0), 1920, 1080);
        assert!(!short_col && !tall_col);
        assert!((short_rect.width() - expected_1400.player_w).abs() < 0.1);
        assert!((short_rect.width() - tall_rect.width()).abs() < 0.01);
        assert!((short_rect.height() - tall_rect.height()).abs() < 0.01);
        assert!((tall_rect.height() - expected_1400.player_w * 9.0 / 16.0).abs() < 0.1);

        let (wide_21_9, _) = run(vec2(1400.0, 800.0), 2560, 1080);
        assert!((wide_21_9.width() - expected_1400.player_w).abs() < 0.1);
        assert!((wide_21_9.height() - expected_1400.player_w * 1080.0 / 2560.0).abs() < 0.2);

        let (max_rect, _) = run(vec2(2200.0, 900.0), 1920, 1080);
        assert!((max_rect.width() - 1337.0).abs() < 0.1);
        assert!((max_rect.height() - 1337.0 * 9.0 / 16.0).abs() < 0.2);
        assert!(
            max_rect.left() > 100.0,
            "max layout should center horizontally"
        );

        let (narrow_rect, narrow_col) = run(vec2(900.0, 800.0), 1920, 1080);
        assert!(
            narrow_col,
            "narrow single-column must default comments collapsed"
        );
        assert!((narrow_rect.width() - 892.0).abs() < 0.1);

        let (tiny_rect, tiny_col) = run(vec2(500.0, 800.0), 1920, 1080);
        assert!(tiny_col);
        assert!((tiny_rect.width() - 492.0).abs() < 0.1);

        let (_restored_rect, restored_col) = run(vec2(1400.0, 800.0), 1920, 1080);
        assert!(
            !restored_col,
            "returning wide must restore expanded comments"
        );
    }

    #[test]
    fn watch_below_grid_scales_3_2_1_and_morphs_card_positions() {
        let (c3_hi, w3_hi) = watch_below_grid_metrics(1060.0);
        let (c3_lo, w3_lo) = watch_below_grid_metrics(760.0);
        assert_eq!((c3_hi, c3_lo), (3, 3));
        assert!(w3_hi > w3_lo && w3_lo >= 240.0);

        let (c2_hi, w2_hi) = watch_below_grid_metrics(759.0);
        let (c2_lo, w2_lo) = watch_below_grid_metrics(480.0);
        assert_eq!((c2_hi, c2_lo), (2, 2));
        assert!(w2_hi > w2_lo && w2_lo >= 230.0);

        let (c1_hi, w1_hi) = watch_below_grid_metrics(479.0);
        let (c1_lo, w1_lo) = watch_below_grid_metrics(320.0);
        assert_eq!((c1_hi, c1_lo), (1, 1));
        assert!(w1_hi > w1_lo);

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let card_ctx = CardViewCtx::default();
        let cards: Vec<VideoCard> = (1..=4)
            .map(|i| VideoCard {
                id: format!("rel{i}"),
                title: format!("Up Next {i}"),
                channel: "Chan".into(),
                ..Default::default()
            })
            .collect();

        let card_bounds = |out: &egui::FullOutput, label: &str| {
            out.platform_output
                .accesskit_update
                .as_ref()
                .and_then(|u| {
                    u.nodes.iter().find_map(|(_, n)| {
                        (n.label() == Some(label))
                            .then_some(n.bounds()?)
                            .map(|b| (b.x0 as f32, b.y0 as f32, (b.x1 - b.x0) as f32))
                    })
                })
                .expect("card bounds missing")
        };

        // Settled 3-column layout: cards 1, 2, 3 share one row; card 4 starts row 2.
        let mut acts = Vec::new();
        let mut out3 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(960.0, 900.0),
                )),
                time: Some(0.0),
                ..Default::default()
            },
            |ui| {
                draw_watch_related_feed(
                    ui,
                    &[],
                    &cards,
                    &card_ctx,
                    false,
                    None,
                    true,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out3.textures_delta.clear();
        let (x1_3, y1_3, w1_3) = card_bounds(&out3, "Up Next 1");
        let (x3_3, y3_3, _) = card_bounds(&out3, "Up Next 3");
        let (_, y4_3, _) = card_bounds(&out3, "Up Next 4");
        assert!((y1_3 - y3_3).abs() < 1.0 && x3_3 > x1_3 + w1_3);
        assert!(y4_3 > y1_3 + 100.0);

        // Shrink to 2-column layout (700 px): frame at t = 0 starts morphing card 3
        // from row 1 col 3 instead of snapping instantaneously to row 2 col 1.
        let mut out_morph = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(700.0, 900.0),
                )),
                time: Some(0.1),
                ..Default::default()
            },
            |ui| {
                draw_watch_related_feed(
                    ui,
                    &[],
                    &cards,
                    &card_ctx,
                    false,
                    None,
                    true,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out_morph.textures_delta.clear();
        // Mid-morph at +140 ms (half of MORPH_SECS = 280 ms): strictly between 3-col and 2-col.
        let mut out_mid = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(700.0, 900.0),
                )),
                time: Some(0.24),
                ..Default::default()
            },
            |ui| {
                draw_watch_related_feed(
                    ui,
                    &[],
                    &cards,
                    &card_ctx,
                    false,
                    None,
                    true,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out_mid.textures_delta.clear();
        let (x3_mid, y3_mid, _) = card_bounds(&out_mid, "Up Next 3");
        // Settled 2-column frame at +350 ms: card 3 lands on row 2 col 1.
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(700.0, 900.0),
                )),
                time: Some(0.45),
                ..Default::default()
            },
            |ui| {
                draw_watch_related_feed(
                    ui,
                    &[],
                    &cards,
                    &card_ctx,
                    false,
                    None,
                    true,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out2.textures_delta.clear();
        let (x1_2, y1_2, w1_2) = card_bounds(&out2, "Up Next 1");
        let (x3_2, y3_2, _) = card_bounds(&out2, "Up Next 3");
        assert!((x3_2 - x1_2).abs() < 1.0 && y3_2 > y1_2 + 100.0);
        assert!(w1_2 > w1_3);
        assert!(
            x3_mid > x3_2 + 20.0 && x3_mid < x3_3 - 20.0,
            "card 3 x should morph smoothly: start={x3_3}, mid={x3_mid}, end={x3_2}"
        );
        assert!(
            y3_mid > y3_3 + 20.0 && y3_mid < y3_2 - 20.0,
            "card 3 y should morph smoothly: start={y3_3}, mid={y3_mid}, end={y3_2}"
        );

        // Shrink to 1-column layout (420 px) and settle: cards stack vertically.
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(420.0, 1200.0),
                )),
                time: Some(1.0),
                ..Default::default()
            },
            |ui| {
                draw_watch_related_feed(
                    ui,
                    &[],
                    &cards,
                    &card_ctx,
                    false,
                    None,
                    true,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out1.textures_delta.clear();
        let mut out1_end = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(420.0, 1200.0),
                )),
                time: Some(1.4),
                ..Default::default()
            },
            |ui| {
                draw_watch_related_feed(
                    ui,
                    &[],
                    &cards,
                    &card_ctx,
                    false,
                    None,
                    true,
                    &mut thumbs,
                    &mut acts,
                );
            },
        );
        out1_end.textures_delta.clear();
        let (x1_1, y1_1, _) = card_bounds(&out1_end, "Up Next 1");
        let (x2_1, y2_1, _) = card_bounds(&out1_end, "Up Next 2");
        assert!((x1_1 - x2_1).abs() < 1.0 && y2_1 > y1_1 + 100.0);
    }

    #[test]
    fn watch_sidebar_to_below_morphs_both_directions_and_respects_reduced_motion() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let ctx = egui::Context::default();
        let empty_set = HashSet::new();
        let net = NetTelemetry::default();
        let card_ctx = CardViewCtx::default();

        let mut run_at = |w: f32, time: f64| -> egui::Rect {
            let status = PlaybackStatus {
                phase: PlaybackPhase::Playing,
                width: 1920,
                height: 1080,
                duration: 120.0,
                ..Default::default()
            };
            let props = WatchPageProps {
                tex_id: Some(egui::TextureId::User(9)),
                fx: None,
                active_video_id: Some("vid_morph"),
                watch: None,
                loading_watch: false,
                loading_related: false,
                can_undo_sponsor: false,
                library_flags: VideoLibraryFlags::default(),
                playlists: &[],
                watched_ids: &empty_set,
                signed_in: false,
                account_liked: None,
                account_subscribed: None,
                account_playlists: None,
                download_private: false,
                download_authorized: None,
                downloads_external_dir: String::new(),
                offline_notice: None,
                queue_pos: None,
                queue_len: 0,
                comments: &[],
                expanded_comments: &empty_set,
                replies: None,
                loading_comments: false,
                has_more_comments: false,
                comments_token: None,
                caption_cues: &[],
                caption_track: None,
                caption_tlang: None,
                sub_font_scale: 1.0,
                sub_bottom_margin: 20.0,
                sub_bg_alpha: 205,
                sponsor_skip: false,
                sponsor_segments: &[],
                sb_categories: "",
                sb_channel_excluded: false,
                sponsor_note: None,
                ryd_enabled: false,
                ryd_votes: None,
                dearrow_enabled: false,
                dearrow_info: None,
                dearrow_show_original: false,
                live_chat_open: false,
                live_chat_messages: &[],
                has_live_chat: false,
                quality: QualityMode::Auto,
                audio_lang: None,
                status: &status,
                render_fps: 0.0,
                ui_fps: 60.0,
                cpu_gl_ms: 0.0,
                gpu_gl_ms: None,
                stream_summary: "",
                video_bitrate: 0,
                audio_bitrate: 0,
                dynamic_range: DynamicRange::Sdr,
                bit_depth: 8,
                volume: 100.0,
                speed: 1.0,
                loudnorm: false,
                autoplay_policy: AutoplayPolicy::QueueOrPlaylist,
                repeat_mode: RepeatMode::Off,
                tone_mapping: ToneMapping::Hable,
                safe_mode: false,
                interpolation: false,
                audio_devices: &[],
                selected_audio_device: "auto",
                show_stats: false,
                buffer_profile: BufferProfile::Balanced,
                power_mode: PowerMode::Balanced,
                video_variants: &[],
                playing_tier: 0,
                audio_tracks: &[],
                net: &net,
                abr_note: None,
                recovery_attempts: 0,
                status_note: None,
                pip_open: false,
                audio_only: false,
                always_on_top: false,
                scroll_wheel_volume: true,
            };
            let mut show_full_desc = false;
            let mut comment_heights = Vec::new();
            let mut video_size_px = [0, 0];
            let mut acts = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(w, 800.0))),
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ui, |ui| {
                            watch_page(
                                ui,
                                &props,
                                &[],
                                &card_ctx,
                                &mut show_full_desc,
                                &mut comment_heights,
                                &mut video_size_px,
                                &mut thumbs,
                                &mut acts,
                            );
                        });
                },
            );
            out.textures_delta.clear();
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique("last-watch-stage-rect")))
                .expect("stage rect missing")
        };

        // Settled side-by-side at 1280 px.
        let wide_settled = run_at(1280.0, 0.0);
        // Shrink below breakpoint (960 px): starts morphing over 280 ms.
        let _ = run_at(960.0, 0.1);
        let shrink_mid = run_at(960.0, 0.24);
        let narrow_settled = run_at(960.0, 0.45);
        assert!(
            shrink_mid.width() > 400.0 && shrink_mid.width() < narrow_settled.width() - 20.0,
            "wide->narrow stage width should ease smoothly: start={}, mid={}, end={}",
            wide_settled.width(),
            shrink_mid.width(),
            narrow_settled.width()
        );
        assert!((narrow_settled.width() - 952.0).abs() < 0.5);

        // Reverse: grow back above breakpoint (1280 px) eases smoothly from full width back.
        let _ = run_at(1280.0, 1.0);
        let grow_mid = run_at(1280.0, 1.14);
        let wide_again = run_at(1280.0, 1.35);
        assert!(
            grow_mid.width() > wide_again.width() + 20.0 && grow_mid.width() < 1260.0,
            "narrow->wide stage width should ease smoothly: mid={}, end={}",
            grow_mid.width(),
            wide_again.width()
        );
        assert!((wide_again.width() - wide_settled.width()).abs() < 0.5);

        // Reduced motion snaps instantaneously.
        ctx.global_style_mut(|s| s.animation_time = 0.0);
        let snap_narrow = run_at(960.0, 2.0);
        assert!((snap_narrow.width() - 952.0).abs() < 0.5);
    }

    #[test]
    fn mini_players_follow_light_and_dark_themes() {
        let ctx = egui::Context::default();
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 720.0));
        let status = PlaybackStatus {
            duration: 180.0,
            time_pos: 42.0,
            width: 1280,
            height: 720,
            ..Default::default()
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut thumbs = ThumbCache::new(rt.handle().clone(), reqwest::Client::new());
        let lum = |c: Color32| {
            let [r, g, b, _] = c.to_srgba_unmultiplied();
            0.2126 * (r as f32 / 255.0) + 0.7152 * (g as f32 / 255.0) + 0.0722 * (b as f32 / 255.0)
        };
        let has_fill = |out: &egui::FullOutput, want: Color32| -> bool {
            fn walk(s: &egui::Shape, want: Color32) -> bool {
                match s {
                    egui::Shape::Rect(r) => r.fill == want,
                    egui::Shape::Vec(v) => v.iter().any(|x| walk(x, want)),
                    _ => false,
                }
            }
            out.shapes.iter().any(|cs| walk(&cs.shape, want))
        };
        let text_colors = |out: &egui::FullOutput, needle: &str| -> Vec<Color32> {
            fn walk(s: &egui::Shape, needle: &str, out: &mut Vec<Color32>) {
                match s {
                    egui::Shape::Text(t) if t.galley.job.text.contains(needle) => {
                        for sec in &t.galley.job.sections {
                            out.push(sec.format.color);
                        }
                    }
                    egui::Shape::Vec(v) => {
                        for x in v {
                            walk(x, needle, out);
                        }
                    }
                    _ => {}
                }
            }
            let mut cols = Vec::new();
            for cs in &out.shapes {
                walk(&cs.shape, needle, &mut cols);
            }
            cols
        };
        for (idx, (scheme, dark, want_bg)) in [
            (
                crate::storage::global::Scheme::Light,
                false,
                Color32::from_rgb(248, 248, 248),
            ),
            (
                crate::storage::global::Scheme::Dark,
                true,
                Color32::from_rgb(20, 22, 27),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            crate::ui::design::install(&ctx, scheme, true);
            let base = idx as f64 * 10.0;
            let mut acts = Vec::new();
            let mut vsize = [0; 2];
            let mut o_video = egui::FullOutput::default();
            let mut o_audio = egui::FullOutput::default();
            for dt in [0.9, 1.0] {
                o_video = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        time: Some(base + dt),
                        ..Default::default()
                    },
                    |_ui| {
                        mini_player_window(
                            &ctx,
                            bounds,
                            "Sample Title",
                            "Sample Channel",
                            None,
                            1.0,
                            &mut vsize,
                            &status,
                            false,
                            false,
                            &mut acts,
                        );
                    },
                );
                o_video.textures_delta.clear();
            }
            for dt in [1.9, 2.0] {
                o_audio = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(bounds),
                        time: Some(base + dt),
                        ..Default::default()
                    },
                    |_ui| {
                        audio_mini_player_window(
                            &ctx,
                            bounds,
                            "vid12345678",
                            "Sample Audio",
                            "Audio Channel",
                            &mut thumbs,
                            1.0,
                            &status,
                            false,
                            false,
                            &mut acts,
                        );
                    },
                );
                o_audio.textures_delta.clear();
            }
            assert!(
                has_fill(&o_video, want_bg),
                "dark={dark} video mini-player footer missing {want_bg:?}"
            );
            assert!(
                has_fill(&o_video, Color32::from_rgb(10, 11, 14)),
                "dark={dark} video mini-player stage must remain dark"
            );
            assert!(
                has_fill(&o_audio, want_bg),
                "dark={dark} audio mini-player missing {want_bg:?}"
            );
            for (name, out, needle) in [
                ("video mini", &o_video, "Sample Title"),
                ("audio mini", &o_audio, "Sample Audio"),
            ] {
                let cols = text_colors(out, needle);
                assert!(!cols.is_empty(), "dark={dark} {name} title missing");
                for c in cols {
                    assert!(
                        if dark { lum(c) > 0.6 } else { lum(c) < 0.25 },
                        "dark={dark} unreadable {name} title {c:?}"
                    );
                }
            }
        }
    }
}
