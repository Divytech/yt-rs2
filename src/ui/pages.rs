use std::collections::HashSet;

use eframe::egui::{self, Color32, RichText, Sense, Stroke, Ui, Vec2, vec2};

use crate::api::{
    AccountActionKind, CaptionCue, Comment, DeArrowInfo, DynamicRange, LiveChatMessage, RydVotes,
    SkipSegment, VideoCard, WatchLoad, active_caption,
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
    CardViewCtx, chapters_bar_with_source, paint_caption_overlay_styled,
    paint_rich_text_interactive, related_list_scrolled, video_grid_scrolled,
};
use super::controls::{RepliesView, comments_section, watch_controls};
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
    /// Eased morph progress in `0.0..=1.0`.
    pub morph_t: f32,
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
    let draw_size = fit_aspect(stage_size, video_w, video_h);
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
    let rect = egui::Rect::from_center_size(stage_rect.center(), draw_size);
    ui.painter().rect_filled(stage_rect, 0.0, Color32::BLACK);
    if audio_only {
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
        ui.painter().image(id, rect, uv, Color32::WHITE);
    } else if let Some(vid) = video_id.filter(|v| crate::api::is_video_id(v)) {
        // Reuse an already-cached thumbnail when one is known (clicked card,
        // queue entry) instead of fetching `hqdefault.jpg` fresh.
        let cached_url = fx.and_then(|f| f.placeholder_url).filter(|u| !u.is_empty());
        if let Some(cache) = thumbs.as_mut() {
            let url = cached_url.map_or_else(
                || format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg"),
                str::to_owned,
            );
            cache.paint(ui, rect, &url, 0.0);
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
    // Shared-element morph (card -> watch, mini -> watch): fly the cached
    // thumbnail from its source rect into the viewport rect and crossfade the
    // video texture on top. Skipped entirely for PiP/audio-only and reduced
    // motion (the runner never sets a seed then).
    if let Some(fx) = fx
        && let Some(from) = fx.morph_from
        && !pip_open
        && !audio_only
    {
        let t = fx.morph_t;
        let m_rect = egui::Rect::from_min_max(
            lerp_point(from.min, rect.min, t),
            lerp_point(from.max, rect.max, t),
        );
        if t < 1.0 {
            let url = fx.placeholder_url.filter(|u| !u.is_empty());
            if let (Some(cache), Some(url)) = (thumbs.as_mut(), url) {
                cache.paint(ui, m_rect, url, 6.0);
            } else {
                ui.painter()
                    .rect_filled(m_rect, 6.0, ui.visuals().faint_bg_color);
            }
            if let Some(id) = tex_id {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter()
                    .image(id, m_rect, uv, Color32::WHITE.gamma_multiply(t));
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

#[allow(clippy::too_many_arguments)]
pub fn mini_player_bar(
    ui: &mut Ui,
    title: &str,
    mini_video: bool,
    reveal: f32,
    texture: Option<egui::TextureId>,
    video_size_px: &mut [i32; 2],
    status: &PlaybackStatus,
    pip_open: bool,
    audio_only: bool,
    acts: &mut Vec<UiAction>,
) {
    let available = !pip_open && !audio_only;
    let show_video = mini_video && available;
    // Reserve the final height immediately so a resize never shifts a pressed button.
    let height = if show_video || ui.available_width() < 650.0 {
        110.0
    } else {
        76.0
    };
    egui::Panel::bottom("mini-bar")
        .exact_size(height)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if show_video {
                    let size = if ui.available_width() < 720.0 {
                        vec2(112.0, 63.0)
                    } else {
                        vec2(160.0, 90.0)
                    };
                    let draw = fit_aspect(size, status.width, status.height);
                    let px = draw * ui.ctx().pixels_per_point();
                    *video_size_px = [px.x.round() as i32, px.y.round() as i32];
                    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                    ui.painter().rect_filled(rect, 4.0, Color32::BLACK);
                    if let Some(texture) = texture {
                        let target = egui::Rect::from_center_size(
                            rect.center(),
                            draw * (0.96 + 0.04 * reveal),
                        );
                        ui.painter().image(
                            texture,
                            target,
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                            Color32::WHITE.gamma_multiply(reveal),
                        );
                    }
                    if response.on_hover_text("Return to Watch").clicked() {
                        acts.push(UiAction::ReturnToWatchMorph { from: rect });
                    }
                }
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Return to Watch").clicked() {
                            acts.push(UiAction::ReturnToWatch);
                        }
                        if available
                            && ui
                                .selectable_label(mini_video, "Video")
                                .on_hover_text("Show video while browsing")
                                .clicked()
                        {
                            acts.push(UiAction::ToggleMiniVideo);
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
        if loading && cards.is_empty() {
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

pub struct SearchPageProps<'a> {
    pub query: &'a str,
    pub loading: bool,
    pub offline_note: Option<&'a str>,
    pub recent_searches: &'a [SearchHistoryItem],
    pub cards: &'a [VideoCard],
    pub card_ctx: &'a CardViewCtx<'a>,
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
            .size(15.0)
            .strong(),
    );
    if let Some(note) = props.offline_note {
        ui.label(
            RichText::new(note)
                .size(12.0)
                .color(ui.visuals().warn_fg_color),
        );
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
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Local recent:")
                        .size(11.5)
                        .color(ui.visuals().weak_text_color()),
                );
                for s in chips {
                    if ui.small_button(&s.query).clicked() {
                        acts.push(UiAction::SubmitSearch(s.query.clone()));
                    }
                    if ui
                        .small_button(tr!(library_x))
                        .on_hover_text(tr!(library_remove_search_entry))
                        .clicked()
                    {
                        acts.push(UiAction::DeleteSearchEntry(s.query.clone()));
                    }
                }
            });
        }
    }
    ui.add_space(6.0);
    if props.loading && props.cards.is_empty() {
        super::components::skeleton(ui);
    } else if props.cards.is_empty() {
        ui.heading("No matching videos");
        ui.weak("Try another phrase or clear your filters.");
    } else {
        // Fade the first results in after the skeleton; instant under reduced
        // motion.
        let a = super::design::appear(ui, egui::Id::unique("search-content-appear"));
        if a < 1.0 {
            ui.set_opacity(a);
        }
        video_grid_scrolled(
            ui,
            "search-grid",
            props.cards,
            props.card_ctx,
            scroll_y,
            pending_scroll_y,
            Some(thumbs),
            acts,
        );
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
            let height = if stage.x < 760.0 { 118.0 } else { 78.0 };
            let mut bar = ui.available_rect_before_wrap();
            bar.min.y = bar.max.y - height;
            let alpha = super::controls::overlay_visibility(
                ui,
                bar,
                props.status.paused
                    || props.loading_watch
                    || props.status.phase == PlaybackPhase::Error,
            );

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
                if alpha > 0.0 {
                    props.sub_bottom_margin.max(height + 8.0)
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
            if alpha > 0.0 {
                let mut controls = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(bar)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                controls.set_opacity(alpha);
                controls.set_style(ui.ctx().style_of(egui::Theme::Dark));
                egui::Frame::NONE
                    .fill(Color32::from_black_alpha(211))
                    .inner_margin(8)
                    .show(&mut controls, |ui| {
                        watch_controls(ui, &ctrl, acts);
                    });
            }
        });
}

fn paint_telemetry_line(ui: &mut Ui, props: &WatchPageProps<'_>) {
    let status = props.status;
    if !props.show_stats {
        if status.buffering {
            ui.weak("Buffering...");
        }
        if status.duration > 0.0 && status.time_pos > 2.0 && status.aid <= 0 {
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
    let audio_txt = if status.duration > 0.0 && status.time_pos > 2.0 && status.aid <= 0 {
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
    let gap = 12.0;
    let right_w = 340.0;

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

    egui::ScrollArea::vertical()
        .id_salt("watch-main-scroll")
        .show(&mut main_ui, |ui| {
            let avail_w = (ui.available_width() - 10.0).max(320.0);
            let max_h = (ui.ctx().content_rect().height() - 210.0).clamp(320.0, 760.0);
            let compact_h = (avail_w * 9.0 / 16.0).clamp(190.0, max_h);
            let player_h = if props.status.height > props.status.width {
                max_h
            } else {
                compact_h + (max_h - compact_h) * theater_t
            };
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
                props.sub_bottom_margin,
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
            ui.add_space(6.0);

            let ctrl = build_watch_controls(props);
            watch_controls(ui, &ctrl, acts);

            ui.horizontal_wrapped(|ui| {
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
            ui.separator();

            if let Some(note) = props.offline_notice {
                ui.label(
                    RichText::new(note)
                        .size(12.5)
                        .color(ui.visuals().warn_fg_color),
                );
            }
            if props.loading_watch && props.watch.is_none() {
                ui.label("Loading video details...");
            } else if let Some(w) = props.watch {
                let d = &w.details;
                let dearrow_title = props
                    .dearrow_info
                    .and_then(|da| da.title.as_deref())
                    .filter(|_| props.dearrow_enabled && !props.dearrow_show_original);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(dearrow_title.unwrap_or(&d.title))
                            .size(18.0)
                            .strong(),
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
                        && props.dearrow_info.and_then(|da| da.title.as_deref()).is_some()
                        && ui.small_button("[Show DeArrow Title]").clicked()
                    {
                        acts.push(UiAction::ToggleDeArrowOriginal);
                    }
                });
                if !d.hashtags.is_empty() {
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
                ui.horizontal_wrapped(|ui| {
                    if !d.channel_avatar.is_empty() {
                        let (av_r, _) =
                            ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                        thumbs.paint(ui, av_r, &d.channel_avatar, 13.0);
                    }
                    let ch_target = if crate::api::is_channel_id(&d.channel_id) {
                        Some(crate::api::RemoteTarget::Channel(d.channel_id.clone()))
                    } else if d.channel_handle.starts_with('@') {
                        Some(crate::api::RemoteTarget::Channel(d.channel_handle.clone()))
                    } else {
                        None
                    };
                    if let Some(target) = ch_target {
                        if ui.link(RichText::new(&d.channel).strong()).clicked() {
                            acts.push(UiAction::OpenRemote(target));
                        }
                    } else {
                        ui.label(RichText::new(&d.channel).strong());
                    }
                    if d.channel_verified {
                        ui.label(
                            RichText::new("✓")
                                .size(12.0)
                                .color(ui.visuals().hyperlink_color),
                        )
                        .on_hover_text("Verified channel");
                    }
                    if !d.subscribers.is_empty() {
                        ui.label(RichText::new(&d.subscribers).color(ui.visuals().weak_text_color()));
                    }
                    if !d.views.is_empty() {
                        ui.label(
                            RichText::new(format!("• {}", d.views)).color(ui.visuals().weak_text_color()),
                        );
                    }
                    if !d.likes.is_empty() {
                        ui.label(
                            RichText::new(format!("• 👍 {}", d.likes))
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                    if props.ryd_enabled
                        && let Some(ryd) = props.ryd_votes
                    {
                        ui.label(
                            RichText::new(format!("👎 {}", ryd.dislikes))
                                .color(ui.visuals().error_fg_color),
                        )
                        .on_hover_text(format!(
                            "Estimated dislikes via Return YouTube Dislike ({} likes, rating {:.1}/5)",
                            ryd.likes, ryd.rating
                        ));
                    }
                    if !d.duration_text.is_empty() {
                        ui.label(
                            RichText::new(format!("• {}", d.duration_text))
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                    if !d.published.is_empty() {
                        ui.label(
                            RichText::new(format!("• {}", d.published))
                                .color(ui.visuals().weak_text_color()),
                        );
                    }
                    if let Some(qpos) = props.queue_pos {
                        ui.label(
                            RichText::new(format!("• Queue {}/{}", qpos + 1, props.queue_len))
                                .color(ui.visuals().hyperlink_color),
                        );
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if !d.channel_id.is_empty() {
                        let sub_lbl = if props.library_flags.subscribed_channel {
                            tr!(library_subscribed_local)
                        } else {
                            tr!(library_subscribe_local)
                        };
                        if ui
                            .selectable_label(props.library_flags.subscribed_channel, sub_lbl)
                            .clicked()
                        {
                            acts.push(UiAction::ToggleSubscribeCurrent);
                        }
                    }
                    ui.menu_button(tr!(phase6_queue), |ui| {
                        for (label, next) in [
                            (tr!(phase6_play_next), true),
                            (tr!(library_add_to_queue), false),
                        ] {
                            if ui.button(label).clicked() {
                                acts.push(UiAction::Enqueue {
                                    video_id: w.streams.video_id.clone(),
                                    next,
                                });
                                ui.close();
                            }
                        }
                        if props.queue_len > 0 {
                            ui.separator();
                            if ui.button("Previous in Queue").clicked() {
                                acts.push(UiAction::PrevQueue);
                                ui.close();
                            }
                            if ui.button("Next in Queue").clicked() {
                                acts.push(UiAction::NextQueue);
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button(tr!(phase6_share), |ui| {
                        if ui.button(tr!(phase6_copy_link)).clicked() {
                            acts.push(UiAction::CopyVideoLink {
                                video_id: w.streams.video_id.clone(),
                                start: None,
                            });
                            ui.close();
                        }
                        if ui.button(tr!(phase6_copy_timestamp)).clicked() {
                            acts.push(UiAction::CopyVideoLink {
                                video_id: w.streams.video_id.clone(),
                                start: Some(props.status.time_pos.max(0.0) as u64),
                            });
                            ui.close();
                        }
                        if ui.button(tr!(phase6_open_browser)).clicked() {
                            acts.push(UiAction::OpenVideoInBrowser(w.streams.video_id.clone()));
                            ui.close();
                        }
                    });
                    let wl_lbl = if props.library_flags.in_watch_later {
                        "In Watch Later"
                    } else {
                        tr!(library_watch_later_2)
                    };
                    if ui
                        .selectable_label(props.library_flags.in_watch_later, wl_lbl)
                        .clicked()
                    {
                        acts.push(UiAction::ToggleWatchLaterCurrent);
                    }
                    let fav_lbl = if props.library_flags.in_favorites {
                        "Favorited (Local)"
                    } else {
                        "Favorite (Local)"
                    };
                    if ui
                        .selectable_label(props.library_flags.in_favorites, fav_lbl)
                        .clicked()
                    {
                        acts.push(UiAction::ToggleFavoriteCurrent);
                    }
                    let user_pls: Vec<&CollectionSummary> = props
                        .playlists
                        .iter()
                        .filter(|c| c.kind == CollectionKind::Playlist)
                        .collect();
                    if !user_pls.is_empty() {
                        ui.menu_button(tr!(library_add_to_playlist), |ui| {
                            for p in user_pls {
                                if ui.button(&p.name).clicked() {
                                    acts.push(UiAction::AddCurrentToPlaylist(p.id));
                                    ui.close();
                                }
                            }
                        });
                    }
                    if !d.channel_id.is_empty()
                        && ui
                            .selectable_label(props.sb_channel_excluded, "SB Whitelist")
                            .on_hover_text("Skip SponsorBlock segments on this channel?")
                            .clicked()
                    {
                        acts.push(UiAction::ToggleSbExcludeCurrentChannel);
                    }
                    let is_watched = props.watched_ids.contains(&w.streams.video_id);
                    if ui
                        .selectable_label(
                            is_watched,
                            if is_watched { "✓ Watched" } else { "Mark watched" },
                        )
                        .clicked()
                    {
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
                    }
                    if props.status.duration > 15.0
                        && props.status.time_pos >= 5.0
                        && ui.button("Restart 0:00").clicked()
                    {
                        acts.push(UiAction::RestartVideo);
                    }
                });
                if props.signed_in {
                    ui.horizontal_wrapped(|ui| {
                        ui.weak("Google Account:");
                        if ui
                            .selectable_label(props.account_liked == Some(true), "👍 Like (YT)")
                            .clicked()
                        {
                            let act = if props.account_liked == Some(true) {
                                AccountActionKind::RemoveLike
                            } else {
                                AccountActionKind::Like
                            };
                            acts.push(UiAction::AccountPerform(act));
                        }
                        if ui
                            .selectable_label(props.account_liked == Some(false), "👎 Dislike (YT)")
                            .clicked()
                        {
                            let act = if props.account_liked == Some(false) {
                                AccountActionKind::RemoveLike
                            } else {
                                AccountActionKind::Dislike
                            };
                            acts.push(UiAction::AccountPerform(act));
                        }
                        if crate::api::is_channel_id(&d.channel_id) {
                            if ui.button("Subscribe (YT)").clicked() {
                                acts.push(UiAction::AccountPerform(
                                    AccountActionKind::SubscribeChannel(d.channel_id.clone()),
                                ));
                            }
                            if ui.button("Unsubscribe (YT)").clicked() {
                                acts.push(UiAction::AccountPerform(
                                    AccountActionKind::UnsubscribeChannel(d.channel_id.clone()),
                                ));
                            }
                        }
                        if ui.button("Save to YT Watch Later").clicked() {
                            acts.push(UiAction::AccountPerform(
                                AccountActionKind::AddToPlaylist {
                                    playlist_id: "WL".into(),
                                    video_id: w.streams.video_id.clone(),
                                },
                            ));
                        }
                    });
                }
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
                if props.live_chat_open {
                    egui::Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(8, 6))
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
                ui.add_space(6.0);
                chapters_bar_with_source(
                    ui,
                    &d.chapters,
                    d.chapters_official,
                    props.status.time_pos,
                    acts,
                );
                if !d.chapters.is_empty() {
                    ui.add_space(6.0);
                }
                if !d.description.is_empty() {
                    egui::Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let preview: String =
                                if *show_full_desc || d.description.chars().count() <= 220 {
                                    d.description.clone()
                                } else {
                                    format!(
                                        "{}...",
                                        d.description.chars().take(220).collect::<String>()
                                    )
                                };
                            paint_rich_text_interactive(ui, &preview, acts);
                            if d.description.chars().count() > 220
                                && ui
                                    .button(if *show_full_desc {
                                        "Show less"
                                    } else {
                                        "Show more"
                                    })
                                    .clicked()
                            {
                                *show_full_desc = !*show_full_desc;
                            }
                        });
                }
                ui.add_space(10.0);
                if !props.caption_cues.is_empty() {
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
                    ui.add_space(12.0);
                    ui.label(RichText::new("Related").size(15.0).strong());
                    related_pager(ui, d, props.loading_related, acts);
                    ui.allocate_ui(vec2(ui.available_width(), 360.0), |ui| {
                        related_list_scrolled(ui, visible_related, card_ctx, Some(thumbs), acts);
                    });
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
        if rail_alpha < 1.0 {
            right_ui.set_opacity(rail_alpha);
        }
        right_ui.label(RichText::new("Related").size(15.0).strong());
        right_ui.add_space(4.0);
        if let Some(w) = props.watch {
            related_pager(&mut right_ui, &w.details, props.loading_related, acts);
            if !w.details.related.is_empty() || !visible_related.is_empty() {
                related_list_scrolled(&mut right_ui, visible_related, card_ctx, Some(thumbs), acts);
            }
        }
    }
    ui.allocate_rect(full, Sense::hover());
}
