use std::collections::HashSet;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, vec2};

use crate::api::{Comment, CommentSortOption, SPONSOR_CATEGORIES, parse_sb_categories};
use crate::mpv::{PlaybackStatus, ToneMapping, state::PlaybackPhase};
use crate::storage::{AutoplayPolicy, RepeatMode};
use crate::streams::net::{BufferProfile, PowerMode};
use crate::streams::quality::QualityMode;
use crate::thumbs::ThumbCache;

use super::components::paint_rich_text_interactive;
use super::helpers::{UiAction, WatchControls, fmt_time};

const AUTO_HIDE_SECS: f64 = 2.0;
const CONTROLS_FADE_SECS: f64 = 0.16;
const VOL_EXPAND_SECS: f32 = 0.18;
const VOL_FADE_SECS: f32 = 0.14;
const POPUP_ENTER_SECS: f64 = 0.15;
const SETTINGS_NORMAL_WIDTH: f32 = 260.0;
const SETTINGS_FULLSCREEN_WIDTH: f32 = 324.0;

fn menu_bg(dark: bool) -> Color32 {
    super::design::menu_bg(dark)
}

fn settings_compact_id() -> egui::Id {
    egui::Id::unique("settings-popup-compact")
}

#[cfg(test)]
pub(super) fn menu_bg_color() -> Color32 {
    menu_bg(true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WatchPopupKind {
    Settings,
    Chapters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SettingsPage {
    #[default]
    Main,
    Quality,
    Speed,
    Audio,
    Captions,
    CaptionStyle,
    Translation,
    Sponsor,
    Advanced,
    Repeat,
    Autoplay,
    Hdr,
    Device,
    Buffer,
    Power,
}

impl SettingsPage {
    fn title(self) -> &'static str {
        match self {
            Self::Main => "Playback settings",
            Self::Quality => "Quality",
            Self::Speed => "Playback speed",
            Self::Audio => "Audio track",
            Self::Captions => "Captions",
            Self::CaptionStyle => "Caption appearance",
            Self::Translation => "Translate captions",
            Self::Sponsor => "SponsorBlock",
            Self::Advanced => "Advanced settings",
            Self::Repeat => "Repeat",
            Self::Autoplay => "Autoplay",
            Self::Hdr => "HDR tone mapping",
            Self::Device => "Audio device",
            Self::Buffer => "Buffer profile",
            Self::Power => "Power mode",
        }
    }

    fn parent(self) -> Option<Self> {
        match self {
            Self::Main => None,
            Self::Quality
            | Self::Speed
            | Self::Audio
            | Self::Captions
            | Self::Sponsor
            | Self::Advanced => Some(Self::Main),
            Self::CaptionStyle | Self::Translation => Some(Self::Captions),
            Self::Repeat
            | Self::Autoplay
            | Self::Hdr
            | Self::Device
            | Self::Buffer
            | Self::Power => Some(Self::Advanced),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct WatchPopupState {
    open: Option<WatchPopupKind>,
    page: SettingsPage,
    opened_at: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct VolumeExpandState {
    width_t: f32,
    alpha_t: f32,
}

fn popup_state_id() -> egui::Id {
    egui::Id::unique("watch-controls-popup-state")
}

pub fn any_watch_popup_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<WatchPopupState>(popup_state_id()))
        .is_some_and(|s| s.open.is_some())
}

/// Computes the playing quality label (`1080p60`, `2160p30`, `Audio`, etc.).
/// FP4.7: shows the selected stream's advertised quality tier when it is known
/// (a 2:1 1080p stream playing at 1920x960 labels `1080p`, matching the quality
/// menu); falls back to the actually decoded dimensions when no progressive
/// stream was selected (live HLS, unknown tier). Returns `None` when video
/// dimensions are not yet decoded and audio-only is off.
pub fn decoded_quality_badge(
    status: &PlaybackStatus,
    audio_only: bool,
    playing_tier: u64,
) -> Option<String> {
    if audio_only {
        return Some("Audio".to_owned());
    }
    if status.height <= 0 && playing_tier == 0 {
        return None;
    }
    let fps_rounded = status.fps.round() as i64;
    let fps_suffix = match fps_rounded {
        58..=61 => "60".to_owned(),
        29..=31 => "30".to_owned(),
        24..=25 => fps_rounded.to_string(),
        45..=125 => fps_rounded.to_string(),
        _ => String::new(),
    };
    let height = if playing_tier > 0 {
        playing_tier
    } else {
        status.height.max(0) as u64
    };
    Some(format!("{height}p{fps_suffix}"))
}

/// Paints the top-right background-less quality badge over the video stage.
pub fn paint_quality_badge(
    painter: &egui::Painter,
    stage: Rect,
    status: &PlaybackStatus,
    audio_only: bool,
    playing_tier: u64,
    alpha: f32,
) {
    if alpha <= 0.01 {
        return;
    }
    let Some(text) = decoded_quality_badge(status, audio_only, playing_tier) else {
        return;
    };
    let pos = egui::pos2(stage.right() - 18.0, stage.top() + 16.0);
    let font = egui::FontId::proportional(14.0);
    let fade = |c: Color32| {
        if alpha >= 1.0 {
            c
        } else {
            c.gamma_multiply(alpha)
        }
    };
    // Subtle dark shadow matching the HTML reference without any background box.
    painter.text(
        pos + vec2(0.0, 1.0),
        egui::Align2::RIGHT_TOP,
        &text,
        font.clone(),
        fade(Color32::from_black_alpha(190)),
    );
    painter.text(
        pos,
        egui::Align2::RIGHT_TOP,
        text,
        font,
        fade(Color32::WHITE),
    );
}

fn step_toward(cur: f32, target: f32, step: f32) -> f32 {
    if target > cur {
        (cur + step).min(target)
    } else if target < cur {
        (cur - step).max(target)
    } else {
        target
    }
}

/// Computes auto-hide opacity for Watch overlay controls (`2,000 ms` idle timeout,
/// `160 ms` fade). Keeps controls visible while paused, seeking, interacting with
/// popups, or using keyboard navigation.
pub fn overlay_visibility(ui: &Ui, stage: Rect, bar: Rect, keep_open: bool) -> f32 {
    let id = ui.scope_id().with("controls-active");
    let fade_id = id.with("fade-state");
    let (now, dt, active, hover_stage) = ui.input(|i| {
        let hover = i.pointer.hover_pos();
        let moved_in_stage =
            i.pointer.delta() != egui::Vec2::ZERO && hover.is_some_and(|p| stage.contains(p));
        let ptr_down_in_stage = i.pointer.any_down() && hover.is_some_and(|p| stage.contains(p));
        let in_bar = hover.is_some_and(|p| bar.contains(p));
        let key_evt = i
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }));
        (
            i.time,
            i.stable_dt.clamp(0.0, 0.1),
            moved_in_stage || ptr_down_in_stage || in_bar || key_evt,
            hover.is_some_and(|p| stage.contains(p)),
        )
    });
    let keep = keep_open
        || any_watch_popup_open(ui.ctx())
        || egui::Popup::is_any_open(ui.ctx())
        || ui.ctx().egui_wants_keyboard_input();
    let elapsed = ui.data_mut(|d| {
        let previous = d.get_temp::<f64>(id);
        if active || keep || previous.is_none() {
            d.insert_temp(id, now);
            0.0
        } else {
            (now - previous.unwrap_or(now)).max(0.0)
        }
    });
    let shown = elapsed < AUTO_HIDE_SECS;
    if shown && !keep {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(AUTO_HIDE_SECS - elapsed));
    }
    if !shown && hover_stage {
        ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    }
    let reduced = ui.style().animation_time == 0.0;
    let alpha = ui.data_mut(|d| {
        let cur = d.get_temp::<f32>(fade_id).unwrap_or(1.0);
        let target = f32::from(shown);
        let next = if reduced {
            target
        } else {
            step_toward(cur, target, dt / CONTROLS_FADE_SECS as f32)
        };
        d.insert_temp(fade_id, next);
        next
    });
    if (alpha - f32::from(shown)).abs() > 0.005 {
        ui.ctx().request_repaint();
    }
    alpha
}

/// Unified Watch overlay rendered inside both normal and fullscreen Watch viewports:
/// top-left quality badge, bottom gradient scrim, timeline, left/right controls,
/// chapter popup, and playback settings popup.
pub fn watch_overlay_controls(
    ui: &mut Ui,
    stage: Rect,
    ctrl: &WatchControls<'_>,
    morph_alpha: f32,
    acts: &mut Vec<UiAction>,
) {
    let bar_h = if stage.width() < 760.0 { 112.0 } else { 78.0 };
    let bar = Rect::from_min_max(egui::pos2(stage.left(), stage.bottom() - bar_h), stage.max);
    let dragging_timeline = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique("watch-timeline-dragging")))
        .unwrap_or(false);
    let keep = ctrl.status.paused
        || ctrl.audio_only
        || ctrl.pip_open
        || ctrl.status.phase == PlaybackPhase::Seeking
        || ctrl.status.phase == PlaybackPhase::Error
        || dragging_timeline;
    let idle_alpha = overlay_visibility(ui, stage, bar, keep);
    let alpha = (idle_alpha * morph_alpha).clamp(0.0, 1.0);

    paint_quality_badge(
        ui.painter(),
        stage,
        ctrl.status,
        ctrl.audio_only,
        ctrl.playing_tier,
        alpha,
    );
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::unique("watch-overlay-alpha"), alpha));

    // Always evaluate popups while open so Escape/outside-click close cleanly.
    let mut popup = ui
        .ctx()
        .data(|d| d.get_temp::<WatchPopupState>(popup_state_id()))
        .unwrap_or_default();
    if alpha <= 0.01 && popup.open.is_none() {
        return;
    }

    // Bottom dark gradient scrim matching HTML reference:
    // transparent -> rgba(6,9,13,0.40) -> rgba(5,7,11,0.92).
    let scrim_h = (bar_h + 44.0).min(stage.height() * 0.55);
    let scrim = Rect::from_min_max(
        egui::pos2(stage.left(), stage.bottom() - scrim_h),
        stage.max,
    );
    let mid_y = scrim.top() + scrim.height() * 0.37;
    let fade = |c: Color32| {
        if alpha >= 1.0 {
            c
        } else {
            c.gamma_multiply(alpha)
        }
    };
    let mut mesh = egui::epaint::Mesh::default();
    let c_top = Color32::TRANSPARENT;
    let c_mid = fade(Color32::from_rgba_unmultiplied(6, 9, 13, 102));
    let c_bot = fade(Color32::from_rgba_unmultiplied(5, 7, 11, 235));
    let rows = [
        (scrim.top(), c_top),
        (mid_y, c_mid),
        (scrim.bottom(), c_bot),
    ];
    for (y, col) in rows {
        mesh.colored_vertex(egui::pos2(scrim.left(), y), col);
        mesh.colored_vertex(egui::pos2(scrim.right(), y), col);
    }
    mesh.add_triangle(0, 1, 3);
    mesh.add_triangle(0, 3, 2);
    mesh.add_triangle(2, 3, 5);
    mesh.add_triangle(2, 5, 4);
    ui.painter().add(egui::Shape::mesh(mesh));

    let pad_x = if stage.width() < 760.0 { 12.0 } else { 18.0 };
    let pad_b = if ctrl.fullscreen { 14.0 } else { 10.0 };
    let inner = Rect::from_min_max(
        egui::pos2(bar.left() + pad_x, bar.top()),
        egui::pos2(bar.right() - pad_x, bar.bottom() - pad_b),
    );
    let mut controls_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::bottom_up(egui::Align::Min)),
    );
    controls_ui.set_style(ui.ctx().style_of(egui::Theme::Dark));
    controls_ui.multiply_opacity(alpha);

    let (btn_rects, now) = draw_controls_body(&mut controls_ui, ctrl, &mut popup, acts);
    let ctx = ui.ctx().clone();
    draw_active_popup(
        &ctx,
        stage,
        bar.top(),
        ctrl,
        &mut popup,
        btn_rects.gear,
        btn_rects.chapter,
        now,
        acts,
    );
    ctx.data_mut(|d| d.insert_temp(popup_state_id(), popup));
}

/// Standalone Watch controls row kept for unit tests.
#[cfg(test)]
pub fn watch_controls(ui: &mut Ui, ctrl: &WatchControls<'_>, acts: &mut Vec<UiAction>) {
    let mut popup = ui
        .ctx()
        .data(|d| d.get_temp::<WatchPopupState>(popup_state_id()))
        .unwrap_or_default();
    let stage = ui.ctx().content_rect();
    let (btn_rects, now) = ui
        .vertical(|ui| {
            let dragging = super::timeline::timeline(ui, ctrl, acts);
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::unique("watch-timeline-dragging"), dragging));
            draw_control_row(ui, ctrl, &mut popup, acts)
        })
        .inner;
    let ctx = ui.ctx().clone();
    draw_active_popup(
        &ctx,
        stage,
        ui.min_rect().top(),
        ctrl,
        &mut popup,
        btn_rects.gear,
        btn_rects.chapter,
        now,
        acts,
    );
    ctx.data_mut(|d| d.insert_temp(popup_state_id(), popup));
}

#[derive(Default)]
struct ControlAnchors {
    gear: Option<Rect>,
    chapter: Option<Rect>,
}

fn draw_controls_body(
    ui: &mut Ui,
    ctrl: &WatchControls<'_>,
    popup: &mut WatchPopupState,
    acts: &mut Vec<UiAction>,
) -> (ControlAnchors, f64) {
    // Bottom-up layout places the control row flush along the bottom and the timeline above it.
    let anchors_and_time = draw_control_row(ui, ctrl, popup, acts);
    ui.add_space(2.0);
    let dragging = super::timeline::timeline(ui, ctrl, acts);
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::unique("watch-timeline-dragging"), dragging));
    anchors_and_time
}

fn draw_control_row(
    ui: &mut Ui,
    ctrl: &WatchControls<'_>,
    popup: &mut WatchPopupState,
    acts: &mut Vec<UiAction>,
) -> (ControlAnchors, f64) {
    let avail_w = ui.available_width();
    let btn_sz = if avail_w < 680.0 { 32.0 } else { 38.0 };
    let (now, dt, hover_pos) =
        ui.input(|i| (i.time, i.stable_dt.clamp(0.0, 0.1), i.pointer.hover_pos()));
    let mut anchors = ControlAnchors::default();

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = if avail_w < 680.0 { 2.0 } else { 4.0 };
        ui.set_min_height(btn_sz);

        // --- Left side: Play/Pause, Mute + expandable Volume, Timestamp, Chapter ---
        let play_label = if ctrl.status.paused { "Play" } else { "Pause" };
        if icon_btn(
            ui,
            "watch-play",
            play_label,
            btn_sz,
            false,
            true,
            true,
            |p, c, r, col| {
                if ctrl.status.paused {
                    draw_play_glyph(p, c, r * 1.15, col);
                } else {
                    draw_pause_glyph(p, c, r * 1.1, col);
                }
            },
        ) {
            acts.push(UiAction::TogglePause);
        }

        // Mute button + hover-expandable rounded volume slider (180 ms width, 140 ms fade).
        let vol_id = egui::Id::unique("watch-vol-expand");
        let mut vol_st = ui
            .data(|d| d.get_temp::<VolumeExpandState>(vol_id))
            .unwrap_or_default();
        let vol_cluster_id = egui::Id::unique("watch-vol-cluster-rect");
        let prev_cluster = ui.data(|d| d.get_temp::<Rect>(vol_cluster_id));
        let dragging_vol = ui
            .data(|d| d.get_temp::<bool>(vol_id.with("drag")))
            .unwrap_or(false);
        let focus_vol = ui
            .data(|d| d.get_temp::<bool>(vol_id.with("focus")))
            .unwrap_or(false);
        let vol_hovered = prev_cluster.is_some_and(|r| hover_pos.is_some_and(|p| r.contains(p)));
        let vol_open = vol_hovered || dragging_vol || focus_vol;
        let reduced = ui.style().animation_time == 0.0;
        let target_v = f32::from(vol_open);
        if reduced {
            vol_st.width_t = target_v;
            vol_st.alpha_t = target_v;
        } else {
            vol_st.width_t = step_toward(vol_st.width_t, target_v, dt / VOL_EXPAND_SECS);
            vol_st.alpha_t = step_toward(vol_st.alpha_t, target_v, dt / VOL_FADE_SECS);
            if (vol_st.width_t - target_v).abs() > 0.005
                || (vol_st.alpha_t - target_v).abs() > 0.005
            {
                ui.ctx().request_repaint();
            }
        }
        let muted = ctrl.status.muted || ctrl.volume <= 0.0;
        let mute_start = ui.cursor().left_top();
        let mute_label = if muted { "Unmute" } else { "Mute" };
        if icon_btn(
            ui,
            "watch-mute",
            mute_label,
            btn_sz,
            false,
            false,
            true,
            |p, c, r, col| draw_volume_glyph(p, c, r, col, muted),
        ) {
            acts.push(UiAction::ToggleMute);
        }
        let max_vol_w = if avail_w < 820.0 { 64.0 } else { 84.0 };
        let vol_w = max_vol_w * super::design::ease_out_cubic(vol_st.width_t);
        let mut cur_right = mute_start.x + btn_sz;
        let mut vol_drag_now = false;
        let mut vol_focus_now = false;
        if vol_w > 1.0 {
            let (s_rect, s_resp) =
                ui.allocate_exact_size(vec2(vol_w, btn_sz), Sense::click_and_drag());
            cur_right = s_rect.right();
            vol_drag_now = s_resp.dragged();
            vol_focus_now = s_resp.has_focus();
            let alpha = vol_st.alpha_t;
            let track_pad = 6.0;
            let track = Rect::from_min_max(
                egui::pos2(s_rect.left() + 2.0, s_rect.center().y - 2.0),
                egui::pos2(
                    (s_rect.right() - track_pad).max(s_rect.left() + 2.0),
                    s_rect.center().y + 2.0,
                ),
            );
            let frac = if muted {
                0.0
            } else {
                (ctrl.volume / 100.0).clamp(0.0, 1.0) as f32
            };
            if (s_resp.dragged() || s_resp.clicked())
                && let Some(pt) = s_resp.interact_pointer_pos()
                && track.width() > 2.0
            {
                let next_v =
                    (((pt.x - track.left()) / track.width()).clamp(0.0, 1.0) * 100.0) as f64;
                acts.push(UiAction::SetVolume(next_v));
            }
            if alpha > 0.01 && track.width() > 2.0 {
                let p = ui.painter();
                let r_full = CornerRadius::same(2); // fully rounded 4 px track
                p.rect_filled(
                    track,
                    r_full,
                    Color32::from_white_alpha(66).gamma_multiply(alpha),
                );
                let fill_w = track.width() * frac;
                if fill_w > 0.0 {
                    p.rect_filled(
                        Rect::from_min_size(track.min, vec2(fill_w, track.height())),
                        r_full,
                        Color32::from_rgb(0xF5, 0xF6, 0xF7).gamma_multiply(alpha),
                    );
                }
                if vol_w > 18.0 {
                    p.circle_filled(
                        egui::pos2(track.left() + fill_w, track.center().y),
                        6.0,
                        Color32::from_rgb(0xF5, 0xF6, 0xF7).gamma_multiply(alpha),
                    );
                }
            }
            s_resp.widget_info(|| egui::WidgetInfo::slider(true, ctrl.volume, "Volume"));
        }
        let cluster_rect = Rect::from_min_max(
            egui::pos2(mute_start.x - 2.0, mute_start.y - 2.0),
            egui::pos2(cur_right + 4.0, mute_start.y + btn_sz + 2.0),
        );
        ui.data_mut(|d| {
            d.insert_temp(vol_id, vol_st);
            d.insert_temp(vol_cluster_id, cluster_rect);
            d.insert_temp(vol_id.with("drag"), vol_drag_now);
            d.insert_temp(vol_id.with("focus"), vol_focus_now);
        });

        // Timestamp / LIVE badge.
        ui.add_space(4.0);
        if ctrl.is_live {
            draw_live_indicator(ui, ctrl.dvr_enabled, ctrl.status, acts);
        } else {
            ui.label(
                RichText::new(format!(
                    "{} / {}",
                    fmt_time(ctrl.status.time_pos),
                    fmt_time(ctrl.status.duration)
                ))
                .size(12.0)
                .color(Color32::from_rgb(0xE6, 0xE8, 0xEA)),
            );
        }

        // Clickable current chapter name (opens Chapters popup).
        if !ctrl.chapters.is_empty() {
            let cur_title = ctrl
                .chapters
                .iter()
                .rev()
                .find(|c| ctrl.status.time_pos >= c.secs)
                .or_else(|| ctrl.chapters.first())
                .map_or("", |c| c.title.as_str());
            let max_ch_w = (avail_w * 0.24).clamp(90.0, 195.0);
            let ch_open = popup.open == Some(WatchPopupKind::Chapters);
            let resp = ui
                .add_sized(
                    vec2(0.0, btn_sz - 6.0),
                    egui::Button::new(
                        RichText::new(format!("· {cur_title} ▾"))
                            .size(12.0)
                            .color(Color32::from_rgb(0xE0, 0xE4, 0xEA)),
                    )
                    .truncate()
                    .corner_radius(CornerRadius::same(6))
                    .fill(if ch_open {
                        Color32::from_white_alpha(27)
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::NONE),
                )
                .on_hover_text("Show chapters");
            let _ = max_ch_w;
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Show chapters")
            });
            anchors.chapter = Some(resp.rect);
            if resp.clicked() {
                if ch_open {
                    popup.open = None;
                } else {
                    popup.open = Some(WatchPopupKind::Chapters);
                    popup.opened_at = now;
                }
            }
        }

        // --- Right side: Audio-only, Captions, PiP, Settings, Fullscreen ---
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = if avail_w < 680.0 { 2.0 } else { 4.0 };

            let fs_label = if ctrl.fullscreen {
                "Exit fullscreen"
            } else {
                "Fullscreen"
            };
            if icon_btn(
                ui,
                "watch-fullscreen",
                fs_label,
                btn_sz,
                false,
                false,
                true,
                |p, c, r, col| draw_fullscreen_glyph(p, c, r, col, ctrl.fullscreen),
            ) {
                acts.push(UiAction::ToggleFullscreen);
            }

            let gear_open = popup.open == Some(WatchPopupKind::Settings);
            let (gear_clicked, gear_rect) = icon_btn_rect(
                ui,
                "watch-settings",
                "Playback settings",
                btn_sz,
                gear_open,
                false,
                true,
                draw_gear_glyph,
            );
            anchors.gear = Some(gear_rect);
            if gear_clicked {
                if gear_open {
                    popup.open = None;
                } else {
                    popup.open = Some(WatchPopupKind::Settings);
                    popup.page = SettingsPage::Main;
                    popup.opened_at = now;
                }
            }

            if icon_btn(
                ui,
                "watch-pip",
                "Picture-in-Picture",
                btn_sz,
                ctrl.pip_open,
                false,
                true,
                draw_pip_glyph,
            ) {
                acts.push(UiAction::TogglePip);
            }

            let cc_on = ctrl.selected_caption.is_some();
            let cc_enabled = !ctrl.captions.is_empty();
            if icon_btn(
                ui,
                "watch-cc",
                "Captions",
                btn_sz,
                cc_on,
                false,
                cc_enabled,
                draw_cc_glyph,
            ) && cc_enabled
            {
                if cc_on {
                    acts.push(UiAction::SelectCaption(None));
                } else {
                    acts.push(UiAction::SelectCaption(Some(0)));
                }
            }

            if icon_btn(
                ui,
                "watch-audio-only",
                "Audio-only mode",
                btn_sz,
                ctrl.audio_only,
                false,
                true,
                draw_headphones_glyph,
            ) {
                acts.push(UiAction::ToggleAudioOnly);
            }
        });
    });

    (anchors, now)
}

#[allow(clippy::too_many_arguments)]
fn draw_active_popup(
    ctx: &egui::Context,
    stage: Rect,
    bar_top: f32,
    ctrl: &WatchControls<'_>,
    popup: &mut WatchPopupState,
    gear_rect: Option<Rect>,
    chapter_rect: Option<Rect>,
    now: f64,
    acts: &mut Vec<UiAction>,
) {
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        popup.open = None;
    }
    let settings = popup.open == Some(WatchPopupKind::Settings);
    let motion = super::motion::Popover::begin(
        ctx,
        egui::Id::unique("watch-settings-popup"),
        gear_rect.unwrap_or(stage).center(),
        settings,
    );
    let Some(kind) = popup.open else {
        return;
    };
    let reduced = settings || ctx.global_style().animation_time == 0.0;
    let enter_t = if reduced {
        1.0
    } else {
        let elapsed = (now - popup.opened_at).max(0.0);
        if elapsed < POPUP_ENTER_SECS {
            ctx.request_repaint();
            super::design::ease_out_cubic((elapsed / POPUP_ENTER_SECS) as f32)
        } else {
            1.0
        }
    };
    let slide_y = (1.0 - enter_t) * 6.0;
    let max_h = (stage.height() - 105.0).clamp(160.0, 480.0);
    let fade = |c: Color32| {
        if enter_t >= 1.0 {
            c
        } else {
            c.gamma_multiply(enter_t)
        }
    };

    let compact_settings = kind == WatchPopupKind::Settings && !ctrl.fullscreen;
    let (width, pos_x, area_id) = match kind {
        WatchPopupKind::Settings => {
            let target_w = if ctrl.fullscreen {
                SETTINGS_FULLSCREEN_WIDTH
            } else {
                SETTINGS_NORMAL_WIDTH
            };
            let min_w = if ctrl.fullscreen { 220.0 } else { 200.0 };
            let w = target_w.min((stage.width() - 36.0).max(min_w));
            let x = (stage.right() - 18.0 - w).max(stage.left() + 8.0);
            (w, x, "watch-settings-popup")
        }
        WatchPopupKind::Chapters => {
            let w = 350.0_f32.min((stage.width() - 36.0).max(220.0));
            let x = (stage.left() + 18.0).min((stage.right() - w - 8.0).max(stage.left() + 8.0));
            (w, x, "watch-chapters-popup")
        }
    };
    ctx.data_mut(|d| d.insert_temp(settings_compact_id(), compact_settings));
    let bottom_y = (bar_top - 8.0)
        .min(stage.bottom() - 70.0)
        .max(stage.top() + max_h);
    let est_h = if compact_settings {
        max_h.min(320.0)
    } else {
        max_h.min(380.0)
    };
    let top_y = (bottom_y - est_h).max(stage.top() + 8.0) + slide_y;

    let dark = ctx.global_style().visuals.dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
    let bg = menu_bg(dark);
    let mut popup_rect = Rect::NOTHING;
    let mut close_now = false;
    egui::Area::new(egui::Id::unique(area_id))
        .fade_in(!settings)
        .order(egui::Order::Tooltip)
        .fixed_pos(egui::pos2(pos_x, top_y))
        .show(ctx, |ui| {
            ui.set_style(super::design::popup_menu_style(ctx, dark, bg));
            ui.set_width(width);
            ui.set_max_height(max_h);
            if enter_t < 1.0 {
                ui.multiply_opacity(enter_t);
            }
            let frame_resp = egui::Frame::NONE
                .fill(fade(bg))
                .stroke(Stroke::new(1.0, fade(pp.border)))
                .corner_radius(CornerRadius::same(12))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 42,
                    spread: 0,
                    color: fade(Color32::from_black_alpha(160)),
                })
                .show(ui, |ui| {
                    ui.set_width(width);
                    match kind {
                        WatchPopupKind::Chapters => {
                            popup_header(ui, "Chapters", false, &mut close_now);
                            egui::ScrollArea::vertical()
                                .id_salt("watch-chapters-scroll")
                                .max_height((max_h - 54.0).max(100.0))
                                .show(ui, |ui| {
                                    ui.add_space(4.0);
                                    let active_idx = ctrl.chapters.iter().rposition(|c| {
                                        ctrl.status.time_pos >= c.secs
                                            && (ctrl.status.duration <= 0.0
                                                || c.secs < ctrl.status.duration)
                                    });
                                    for (idx, ch) in ctrl.chapters.iter().enumerate() {
                                        if ctrl.status.duration > 0.0
                                            && ch.secs >= ctrl.status.duration
                                        {
                                            continue;
                                        }
                                        let is_cur = active_idx == Some(idx);
                                        if chapter_row(ui, ch, is_cur) {
                                            acts.push(UiAction::Seek(ch.secs));
                                            close_now = true;
                                        }
                                    }
                                    ui.add_space(4.0);
                                });
                        }
                        WatchPopupKind::Settings => {
                            let mut go_back = false;
                            let show_back = popup.page.parent().is_some();
                            let header_back = popup_header_with_back(
                                ui,
                                popup.page.title(),
                                show_back,
                                &mut go_back,
                                &mut close_now,
                            );
                            if (header_back || go_back)
                                && let Some(parent) = popup.page.parent()
                            {
                                popup.page = parent;
                            }
                            egui::ScrollArea::vertical()
                                .id_salt(("watch-settings-scroll", popup.page as u8))
                                .max_height(
                                    (max_h - if compact_settings { 44.0 } else { 54.0 }).max(100.0),
                                )
                                .show(ui, |ui| {
                                    draw_settings_page(ui, ctrl, &mut popup.page, acts);
                                });
                        }
                    }
                });
            popup_rect = frame_resp.response.rect;
        });
    if settings {
        popup_rect = motion.finish(ctx, popup_rect, egui::Id::unique(popup.page as u8));
    }

    // Close on outside click (ignore clicks on the toggle button itself).
    let outside_click = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer.press_origin().is_some_and(|p| {
                let in_popup = popup_rect.contains(p);
                let in_trigger = match kind {
                    WatchPopupKind::Settings => gear_rect.is_some_and(|r| r.contains(p)),
                    WatchPopupKind::Chapters => chapter_rect.is_some_and(|r| r.contains(p)),
                };
                !in_popup && !in_trigger
            })
    });
    if close_now || outside_click {
        popup.open = None;
    }
}

fn popup_header(ui: &mut Ui, title: &str, _show_back: bool, close: &mut bool) {
    let mut unused = false;
    let _ = popup_header_with_back(ui, title, false, &mut unused, close);
}

fn popup_header_with_back(
    ui: &mut Ui,
    title: &str,
    show_back: bool,
    back: &mut bool,
    close: &mut bool,
) -> bool {
    let compact = ui
        .data(|d| d.get_temp::<bool>(settings_compact_id()))
        .unwrap_or(false);
    let mut pressed_back = false;
    let margin = if compact {
        egui::Margin::symmetric(10, 7)
    } else {
        egui::Margin::symmetric(12, 10)
    };
    let btn_sz = if compact { 25.0 } else { 28.0 };
    let title_sz = if compact { 13.0 } else { 14.0 };
    let dark = ui.visuals().dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
    egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
        ui.horizontal(|ui| {
            if show_back
                && icon_btn(
                    ui,
                    "popup-back",
                    "Back",
                    btn_sz,
                    false,
                    false,
                    true,
                    |p, c, r, col| {
                        p.line_segment(
                            [c + vec2(r * 0.35, -r * 0.8), c + vec2(-r * 0.45, 0.0)],
                            Stroke::new(1.7, col),
                        );
                        p.line_segment(
                            [c + vec2(-r * 0.45, 0.0), c + vec2(r * 0.35, r * 0.8)],
                            Stroke::new(1.7, col),
                        );
                    },
                )
            {
                *back = true;
                pressed_back = true;
            }
            ui.label(RichText::new(title).size(title_sz).strong().color(if dark {
                Color32::WHITE
            } else {
                pp.text
            }));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_btn(
                    ui,
                    "popup-close",
                    "Close",
                    btn_sz,
                    false,
                    false,
                    true,
                    |p, c, r, col| {
                        p.line_segment(
                            [c + vec2(-r * 0.7, -r * 0.7), c + vec2(r * 0.7, r * 0.7)],
                            Stroke::new(1.6, col),
                        );
                        p.line_segment(
                            [c + vec2(-r * 0.7, r * 0.7), c + vec2(r * 0.7, -r * 0.7)],
                            Stroke::new(1.6, col),
                        );
                    },
                ) {
                    *close = true;
                }
            });
        });
    });
    let r = ui.min_rect();
    ui.painter().line_segment(
        [
            egui::pos2(r.left(), ui.cursor().top()),
            egui::pos2(r.right(), ui.cursor().top()),
        ],
        Stroke::new(
            1.0,
            if dark {
                Color32::from_white_alpha(21)
            } else {
                pp.divider
            },
        ),
    );
    pressed_back
}

fn chapter_row(ui: &mut Ui, ch: &crate::api::Chapter, is_current: bool) -> bool {
    let dark = ui.visuals().dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
    let w = (ui.available_width() - 10.0).max(160.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
    let bg = if is_current {
        if dark {
            Color32::from_white_alpha(19)
        } else {
            pp.selected_bg
        }
    } else if resp.hovered() || resp.has_focus() {
        if dark {
            Color32::from_white_alpha(20)
        } else {
            pp.hover_bg
        }
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if is_current {
        Stroke::new(
            1.0,
            if dark {
                Color32::from_white_alpha(38)
            } else {
                pp.border
            },
        )
    } else {
        Stroke::NONE
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        bg,
        stroke,
        egui::StrokeKind::Inside,
    );
    let text_rect = Rect::from_min_max(
        egui::pos2(rect.left() + 10.0, rect.top() + 7.0),
        egui::pos2(rect.right() - 26.0, rect.bottom() - 7.0),
    );
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    inner.spacing_mut().item_spacing.y = 2.0;
    inner.add(
        egui::Label::new(RichText::new(&ch.title).size(13.0).color(if is_current {
            if dark { Color32::WHITE } else { pp.selected_fg }
        } else if dark {
            Color32::from_rgb(0xE5, 0xE9, 0xEE)
        } else {
            pp.text
        }))
        .truncate(),
    );
    inner.add(
        egui::Label::new(RichText::new(fmt_time(ch.secs)).size(11.0).color(if dark {
            Color32::from_rgb(0xB6, 0xBF, 0xC9)
        } else {
            pp.muted
        }))
        .truncate(),
    );
    if is_current {
        ui.painter().circle_filled(
            egui::pos2(rect.right() - 14.0, rect.center().y),
            3.5,
            super::design::SEEKBAR_COLOR,
        );
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            true,
            is_current,
            format!("{} {}", fmt_time(ch.secs), ch.title),
        )
    });
    resp.clicked()
}

fn draw_settings_page(
    ui: &mut Ui,
    ctrl: &WatchControls<'_>,
    page: &mut SettingsPage,
    acts: &mut Vec<UiAction>,
) {
    ui.add_space(4.0);
    match *page {
        SettingsPage::Main => {
            let q_val = if ctrl.quality == QualityMode::Auto {
                match decoded_quality_badge(ctrl.status, ctrl.audio_only, ctrl.playing_tier) {
                    Some(actual) => format!("Auto · {actual}"),
                    None => "Auto".to_owned(),
                }
            } else {
                ctrl.quality.label()
            };
            if menu_sub_row(ui, "Quality", &q_val) {
                *page = SettingsPage::Quality;
            }
            let spd_val = if (ctrl.speed - 1.0).abs() < 0.01 {
                "Normal".to_owned()
            } else {
                format!("{}×", ctrl.speed)
            };
            if menu_sub_row(ui, "Playback speed", &spd_val) {
                *page = SettingsPage::Speed;
            }
            if ctrl.audio_tracks.len() > 1 {
                let aud_val = ctrl
                    .selected_audio_lang
                    .and_then(|l| ctrl.audio_tracks.iter().find(|t| t.lang == l))
                    .map_or("Default", |t| t.label.as_str());
                if menu_sub_row(ui, "Audio track", aud_val) {
                    *page = SettingsPage::Audio;
                }
            }
            if !ctrl.captions.is_empty() {
                let cc_val = ctrl
                    .selected_caption
                    .and_then(|i| ctrl.captions.get(i))
                    .map_or_else(
                        || "Off".to_owned(),
                        |c| match ctrl.selected_tlang {
                            Some(tl) => format!("{} -> {tl}", c.lang),
                            None => c.label.clone(),
                        },
                    );
                if menu_sub_row(ui, "Captions", &cc_val) {
                    *page = SettingsPage::Captions;
                }
            }
            menu_divider(ui);
            if menu_sub_row(
                ui,
                "SponsorBlock",
                if ctrl.sponsor_skip { "On" } else { "Off" },
            ) {
                *page = SettingsPage::Sponsor;
            }
            if menu_toggle_row(ui, "Stats for Nerds", ctrl.show_stats, true) {
                acts.push(UiAction::ToggleStats);
            }
            menu_divider(ui);
            if menu_sub_row(ui, "Advanced settings", "") {
                *page = SettingsPage::Advanced;
            }
        }
        SettingsPage::Quality => {
            menu_section(ui, "Playback preference");
            for preset in [
                QualityMode::Auto,
                QualityMode::BestAvailable,
                QualityMode::BatterySaver,
                QualityMode::DataSaver,
            ] {
                if menu_choice_row(ui, &preset.label(), "", ctrl.quality == preset) {
                    acts.push(UiAction::SelectQuality(preset));
                }
            }
            if !ctrl.variants.is_empty() || ctrl.has_hls {
                menu_divider(ui);
                menu_section(ui, "Available resolutions");
            }
            for (h, fps_list) in ctrl.variants {
                if fps_list.len() > 1 {
                    for &fps in fps_list {
                        let opt = QualityMode::Manual {
                            height: *h,
                            fps: Some(fps),
                        };
                        let badge = match *h {
                            2160 => "4K",
                            1440 => "2K",
                            _ => "",
                        };
                        if menu_choice_row(ui, &opt.label(), badge, ctrl.quality == opt) {
                            acts.push(UiAction::SelectQuality(opt));
                        }
                    }
                } else {
                    let opt = QualityMode::Manual {
                        height: *h,
                        fps: None,
                    };
                    let badge = match *h {
                        2160 => "4K",
                        1440 => "2K",
                        _ => "",
                    };
                    if menu_choice_row(ui, &opt.label(), badge, ctrl.quality == opt) {
                        acts.push(UiAction::SelectQuality(opt));
                    }
                }
            }
            if ctrl.has_hls && menu_choice_row(ui, "HLS", "", ctrl.quality == QualityMode::Hls) {
                acts.push(UiAction::SelectQuality(QualityMode::Hls));
            }
        }
        SettingsPage::Speed => {
            for &sp in &[0.5_f64, 0.75, 1.0, 1.25, 1.5, 2.0] {
                let label = if (sp - 1.0).abs() < 0.01 {
                    "Normal (1×)".to_owned()
                } else {
                    format!("{sp}×")
                };
                if menu_choice_row(ui, &label, "", (ctrl.speed - sp).abs() < 0.01) {
                    acts.push(UiAction::SetSpeed(sp));
                }
            }
        }
        SettingsPage::Audio => {
            if menu_choice_row(ui, "Default", "", ctrl.selected_audio_lang.is_none()) {
                acts.push(UiAction::SelectAudioLang(None));
            }
            for tr in ctrl.audio_tracks {
                if menu_choice_row(
                    ui,
                    &tr.label,
                    "",
                    ctrl.selected_audio_lang == Some(tr.lang.as_str()),
                ) {
                    acts.push(UiAction::SelectAudioLang(Some(tr.lang.clone())));
                }
            }
            menu_divider(ui);
            if menu_action_row(ui, tr!(phase6_save_audio)) {
                acts.push(UiAction::SaveAudioPreference);
            }
        }
        SettingsPage::Captions => {
            if menu_choice_row(ui, "Off", "", ctrl.selected_caption.is_none()) {
                acts.push(UiAction::SelectCaption(None));
            }
            for (idx, tr) in ctrl.captions.iter().enumerate() {
                let txt = if tr.is_auto {
                    format!("{} (auto)", tr.label)
                } else {
                    tr.label.clone()
                };
                if menu_choice_row(
                    ui,
                    &txt,
                    "",
                    ctrl.selected_caption == Some(idx) && ctrl.selected_tlang.is_none(),
                ) {
                    acts.push(UiAction::SelectCaption(Some(idx)));
                }
            }
            menu_divider(ui);
            if ctrl.selected_caption.is_some() && !ctrl.translation_languages.is_empty() {
                let tl_val = ctrl.selected_tlang.unwrap_or("Off");
                if menu_sub_row(ui, "Translate captions", tl_val) {
                    *page = SettingsPage::Translation;
                }
            }
            if menu_sub_row(ui, "Appearance", "") {
                *page = SettingsPage::CaptionStyle;
            }
        }
        SettingsPage::CaptionStyle => {
            ui.add_space(4.0);
            let mut sc = ctrl.sub_font_scale;
            if ui
                .add(egui::Slider::new(&mut sc, 0.6..=2.0).text("Text scale"))
                .changed()
            {
                acts.push(UiAction::SetSubFontScale(sc));
            }
            let mut bm = ctrl.sub_bottom_margin;
            if ui
                .add(egui::Slider::new(&mut bm, 4.0..=160.0).text("Bottom margin"))
                .changed()
            {
                acts.push(UiAction::SetSubBottomMargin(bm));
            }
            let mut alpha = ctrl.sub_bg_alpha;
            if ui
                .add(egui::Slider::new(&mut alpha, 0..=255).text("Background opacity"))
                .changed()
            {
                acts.push(UiAction::SetSubBgAlpha(alpha));
            }
            ui.add_space(4.0);
        }
        SettingsPage::Translation => {
            if let Some(sel_idx) = ctrl.selected_caption {
                for tl in ctrl.translation_languages {
                    if menu_choice_row(
                        ui,
                        &tl.name,
                        "",
                        ctrl.selected_tlang == Some(tl.code.as_str()),
                    ) {
                        acts.push(UiAction::SelectCaptionTranslated {
                            track: sel_idx,
                            tlang: Some(tl.code.clone()),
                        });
                    }
                }
            }
        }
        SettingsPage::Sponsor => {
            if menu_toggle_row(ui, "Enable SponsorBlock", ctrl.sponsor_skip, true) {
                acts.push(UiAction::ToggleSponsorBlock);
            }
            if menu_toggle_row(
                ui,
                "Don't skip on this channel",
                ctrl.sb_channel_excluded,
                true,
            ) {
                acts.push(UiAction::ToggleSbExcludeCurrentChannel);
            }
            menu_divider(ui);
            menu_section(ui, "Skip categories");
            let active_cats = parse_sb_categories(ctrl.sb_categories);
            for &cat in SPONSOR_CATEGORIES {
                let on = active_cats.iter().any(|c| c == cat);
                if menu_choice_row(ui, cat, "", on) {
                    acts.push(UiAction::ToggleSbCategory(cat.to_owned()));
                }
            }
        }
        SettingsPage::Advanced => {
            menu_section(ui, "Playback");
            if menu_sub_row(ui, "Repeat", ctrl.repeat_mode.label()) {
                *page = SettingsPage::Repeat;
            }
            if menu_sub_row(ui, "Autoplay", ctrl.autoplay_policy.label()) {
                *page = SettingsPage::Autoplay;
            }
            let dev_val = ctrl
                .audio_devices
                .iter()
                .find(|d| d.name == ctrl.selected_audio_device)
                .map_or("Autoselect", |d| d.description.as_str());
            if menu_sub_row(ui, "Audio device", dev_val) {
                *page = SettingsPage::Device;
            }
            if menu_toggle_row(ui, "Normalize audio (-16 LUFS)", ctrl.loudnorm, true) {
                acts.push(UiAction::ToggleLoudnorm);
            }
            if menu_sub_row(ui, "HDR tone mapping", ctrl.tone_mapping.label()) {
                *page = SettingsPage::Hdr;
            }
            if menu_toggle_row(
                ui,
                "Frame interpolation",
                ctrl.interpolation,
                !ctrl.safe_mode,
            ) {
                acts.push(UiAction::ToggleInterpolation);
            }
            if menu_sub_row(ui, "Buffer profile", ctrl.buffer_profile.label()) {
                *page = SettingsPage::Buffer;
            }
            if menu_sub_row(ui, "Power mode", ctrl.power_mode.label()) {
                *page = SettingsPage::Power;
            }
            menu_divider(ui);
            menu_section(ui, "Enhancements");
            if menu_toggle_row(ui, "RYD Dislikes", ctrl.ryd_enabled, true) {
                acts.push(UiAction::SetRydEnabled(!ctrl.ryd_enabled));
            }
            if menu_toggle_row(ui, "DeArrow Titles", ctrl.dearrow_enabled, true) {
                acts.push(UiAction::SetDeArrowEnabled(!ctrl.dearrow_enabled));
            }
            menu_divider(ui);
            menu_section(ui, "Tools");
            if menu_action_row(ui, "Step backward 1 frame") {
                acts.push(UiAction::FrameStep(false));
            }
            if menu_action_row(ui, "Step forward 1 frame") {
                acts.push(UiAction::FrameStep(true));
            }
            if menu_action_row(ui, "Save screenshot") {
                acts.push(UiAction::TakeScreenshot);
            }
        }
        SettingsPage::Repeat => {
            for mode in [RepeatMode::Off, RepeatMode::One, RepeatMode::All] {
                if menu_choice_row(ui, mode.label(), "", ctrl.repeat_mode == mode) {
                    let mut cur = ctrl.repeat_mode;
                    for _ in 0..3 {
                        if cur == mode {
                            break;
                        }
                        acts.push(UiAction::CycleRepeatMode);
                        cur = cur.cycle();
                    }
                }
            }
        }
        SettingsPage::Autoplay => {
            for policy in [
                AutoplayPolicy::Off,
                AutoplayPolicy::QueueOrPlaylist,
                AutoplayPolicy::Related,
                AutoplayPolicy::QueueThenRelated,
            ] {
                if menu_choice_row(ui, policy.label(), "", ctrl.autoplay_policy == policy) {
                    acts.push(UiAction::SetAutoplayPolicy(policy));
                }
            }
        }
        SettingsPage::Hdr => {
            let note_col = if ui.visuals().dark_mode {
                Color32::from_rgb(0xA1, 0xAB, 0xB6)
            } else {
                super::design::PopupPalette::from_ui(ui).muted
            };
            ui.label(
                RichText::new("Tone mapping controls SDR output of HDR sources:")
                    .size(11.0)
                    .color(note_col),
            );
            for tm in ToneMapping::ALL {
                if menu_choice_row(ui, tm.label(), "", ctrl.tone_mapping == tm) {
                    acts.push(UiAction::SelectToneMapping(tm));
                }
            }
        }
        SettingsPage::Device => {
            if menu_action_row(ui, "Refresh device list") {
                acts.push(UiAction::RefreshAudioDevices);
            }
            menu_divider(ui);
            if ctrl.audio_devices.is_empty() {
                if menu_choice_row(ui, "Autoselect", "", ctrl.selected_audio_device == "auto") {
                    acts.push(UiAction::SelectAudioDevice("auto".into()));
                }
            } else {
                for dev in ctrl.audio_devices {
                    if menu_choice_row(
                        ui,
                        &dev.description,
                        "",
                        ctrl.selected_audio_device == dev.name,
                    ) {
                        acts.push(UiAction::SelectAudioDevice(dev.name.clone()));
                    }
                }
            }
        }
        SettingsPage::Buffer => {
            for profile in BufferProfile::ALL {
                if menu_choice_row(ui, profile.label(), "", ctrl.buffer_profile == profile) {
                    acts.push(UiAction::SelectBufferProfile(profile));
                }
            }
        }
        SettingsPage::Power => {
            for pm in PowerMode::ALL {
                if menu_choice_row(ui, pm.label(), "", ctrl.power_mode == pm) {
                    acts.push(UiAction::SelectPowerMode(pm));
                }
            }
        }
    }
    ui.add_space(6.0);
}

fn menu_section(ui: &mut Ui, label: &str) {
    let compact = ui
        .data(|d| d.get_temp::<bool>(settings_compact_id()))
        .unwrap_or(false);
    let dark = ui.visuals().dark_mode;
    ui.add_space(if compact { 2.0 } else { 4.0 });
    ui.label(
        RichText::new(label)
            .size(if compact { 10.5 } else { 11.0 })
            .strong()
            .color(if dark {
                Color32::from_rgb(0x9F, 0xAA, 0xB6)
            } else {
                super::design::PopupPalette::for_theme(false).muted
            }),
    );
}

fn menu_divider(ui: &mut Ui) {
    let dark = ui.visuals().dark_mode;
    let compact = ui
        .data(|d| d.get_temp::<bool>(settings_compact_id()))
        .unwrap_or(false);
    let h = if compact { 6.0 } else { 9.0 };
    let r = ui
        .allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0;
    ui.painter().line_segment(
        [
            egui::pos2(r.left() + 6.0, r.center().y),
            egui::pos2(r.right() - 6.0, r.center().y),
        ],
        Stroke::new(
            1.0,
            if dark {
                Color32::from_white_alpha(20)
            } else {
                super::design::PopupPalette::for_theme(false).divider
            },
        ),
    );
}

fn truncated_galley(
    painter: &egui::Painter,
    text: &str,
    font_size: f32,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(
        text.to_owned(),
        egui::TextFormat {
            font_id: egui::FontId::proportional(font_size),
            color,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(16.0),
        max_rows: 1,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    painter.layout_job(job)
}

fn menu_row_base(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    enabled: bool,
    right_reserve: f32,
) -> (Rect, egui::Response) {
    let compact = ui
        .data(|d| d.get_temp::<bool>(settings_compact_id()))
        .unwrap_or(false);
    let w = (ui.available_width() - 6.0).max(160.0);
    let row_h = if compact { 30.0 } else { 36.0 };
    let font_sz = if compact { 12.5 } else { 13.0 };
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let dark = ui.visuals().dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, row_h), sense);
    let bg = if selected {
        Color32::from_rgba_unmultiplied(0xFF, 0x00, 0x33, 0x1A)
    } else if enabled && (resp.hovered() || resp.has_focus()) {
        if dark {
            Color32::from_white_alpha(18)
        } else {
            pp.hover_bg
        }
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
    let text_col = if !enabled {
        if dark {
            Color32::from_white_alpha(100)
        } else {
            pp.muted.gamma_multiply(0.55)
        }
    } else if selected {
        if dark { Color32::WHITE } else { pp.text }
    } else if dark {
        Color32::from_rgb(0xE7, 0xEB, 0xEF)
    } else {
        pp.text
    };
    let max_lbl_w = (rect.width() - 16.0 - right_reserve).max(48.0);
    let galley = truncated_galley(ui.painter(), label, font_sz, text_col, max_lbl_w);
    ui.painter().galley(
        egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y * 0.5),
        galley,
        text_col,
    );
    (rect, resp)
}

fn menu_sub_row(ui: &mut Ui, label: &str, value: &str) -> bool {
    let dark = ui.visuals().dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
    let compact = ui
        .data(|d| d.get_temp::<bool>(settings_compact_id()))
        .unwrap_or(false);
    let val_sz = if compact { 11.5 } else { 12.0 };
    let val_col = if dark {
        Color32::from_rgb(0xAA, 0xB5, 0xC0)
    } else {
        pp.muted
    };
    let approx_w = (ui.available_width() - 6.0).max(160.0);
    let val_galley = if value.is_empty() {
        None
    } else {
        let max_val_w = ((approx_w - 34.0) * 0.42).max(44.0);
        Some(truncated_galley(
            ui.painter(),
            value,
            val_sz,
            val_col,
            max_val_w,
        ))
    };
    let right_reserve = 22.0 + val_galley.as_ref().map_or(0.0, |g| g.size().x + 6.0);
    let (rect, resp) = menu_row_base(ui, label, false, true, right_reserve);
    if let Some(g) = val_galley {
        ui.painter().galley(
            egui::pos2(
                rect.right() - 22.0 - g.size().x,
                rect.center().y - g.size().y * 0.5,
            ),
            g,
            val_col,
        );
    }
    ui.painter().text(
        egui::pos2(rect.right() - 10.0, rect.center().y),
        egui::Align2::CENTER_CENTER,
        "›",
        egui::FontId::proportional(16.0),
        if dark {
            Color32::from_rgb(0xA6, 0xB3, 0xBE)
        } else {
            pp.icon
        },
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.clicked()
}

fn menu_choice_row(ui: &mut Ui, label: &str, badge: &str, selected: bool) -> bool {
    let dark = ui.visuals().dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
    let badge_w = if badge.is_empty() { 0.0 } else { 28.0 };
    let right_reserve = (if selected { 24.0 } else { 10.0 }) + badge_w;
    let (rect, resp) = menu_row_base(ui, label, selected, true, right_reserve);
    if !badge.is_empty() {
        ui.painter().text(
            egui::pos2(rect.right() - 30.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            badge,
            egui::FontId::proportional(11.5),
            if selected {
                if dark { Color32::WHITE } else { pp.text }
            } else if dark {
                Color32::from_rgb(0xAA, 0xB5, 0xC0)
            } else {
                pp.muted
            },
        );
    }
    if selected {
        ui.painter().text(
            egui::pos2(rect.right() - 13.0, rect.center().y),
            egui::Align2::CENTER_CENTER,
            "✓",
            egui::FontId::proportional(13.0),
            super::design::SEEKBAR_COLOR,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    resp.clicked()
}

fn menu_toggle_row(ui: &mut Ui, label: &str, checked: bool, enabled: bool) -> bool {
    let dark = ui.visuals().dark_mode;
    let (rect, resp) = menu_row_base(ui, label, false, enabled, 46.0);
    let track = Rect::from_center_size(
        egui::pos2(rect.right() - 22.0, rect.center().y),
        vec2(30.0, 17.0),
    );
    let track_fill = if checked {
        super::design::SEEKBAR_COLOR
    } else if dark {
        Color32::from_rgb(0x42, 0x4B, 0x55)
    } else {
        Color32::from_rgb(0xD4, 0xD9, 0xE2)
    };
    let track_stroke = if checked {
        Stroke::NONE
    } else if dark {
        Stroke::new(1.0, Color32::from_rgb(0x69, 0x75, 0x80))
    } else {
        Stroke::new(1.0, Color32::from_rgb(0x9A, 0xA3, 0xB2))
    };
    ui.painter().rect(
        track,
        CornerRadius::same(9),
        track_fill,
        track_stroke,
        egui::StrokeKind::Inside,
    );
    let knob_x = if checked {
        track.right() - 8.5
    } else {
        track.left() + 8.5
    };
    ui.painter().circle_filled(
        egui::pos2(knob_x, track.center().y),
        5.5,
        if checked || !dark {
            Color32::WHITE
        } else {
            Color32::from_rgb(0xC9, 0xD0, 0xD7)
        },
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, checked, label));
    enabled && resp.clicked()
}

fn menu_action_row(ui: &mut Ui, label: &str) -> bool {
    let (_, resp) = menu_row_base(ui, label, false, true, 12.0);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn icon_btn(
    ui: &mut Ui,
    _id: &str,
    label: &str,
    size: f32,
    active: bool,
    primary: bool,
    enabled: bool,
    draw_glyph: impl FnOnce(&egui::Painter, Pos2, f32, Color32),
) -> bool {
    icon_btn_rect(ui, _id, label, size, active, primary, enabled, draw_glyph).0
}

#[allow(clippy::too_many_arguments)]
fn icon_btn_rect(
    ui: &mut Ui,
    _id: &str,
    label: &str,
    size: f32,
    active: bool,
    primary: bool,
    enabled: bool,
    draw_glyph: impl FnOnce(&egui::Painter, Pos2, f32, Color32),
) -> (bool, Rect) {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let dark = ui.visuals().dark_mode;
    let pp = super::design::PopupPalette::for_theme(dark);
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), sense);
    let hovered = enabled && (resp.hovered() || resp.has_focus());
    let bg = if primary {
        if hovered {
            Color32::from_white_alpha(54) // ~21% white hover
        } else {
            Color32::from_white_alpha(31) // ~12% white default
        }
    } else if active || hovered {
        if dark {
            Color32::from_white_alpha(28)
        } else {
            pp.hover_bg
        }
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active && !primary {
        Stroke::new(
            1.0,
            if dark {
                Color32::from_white_alpha(39)
            } else {
                pp.border
            },
        )
    } else {
        Stroke::NONE
    };
    let r_corner = if primary { 10 } else { 8 };
    ui.painter().rect(
        rect,
        CornerRadius::same(r_corner),
        bg,
        stroke,
        egui::StrokeKind::Inside,
    );
    let col = if enabled {
        if dark {
            Color32::from_rgb(0xF5, 0xF6, 0xF7)
        } else {
            pp.icon
        }
    } else if dark {
        Color32::from_white_alpha(105)
    } else {
        pp.muted.gamma_multiply(0.55)
    };
    draw_glyph(ui.painter(), rect.center(), size * 0.23, col);
    if active && !primary {
        ui.painter().circle_filled(
            egui::pos2(rect.center().x, rect.bottom() - 4.0),
            2.0,
            super::design::SEEKBAR_COLOR,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, label));
    let resp = resp.on_hover_text(label);
    (enabled && resp.clicked(), rect)
}

fn draw_play_glyph(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    p.add(egui::Shape::convex_polygon(
        vec![
            c + vec2(-r * 0.6, -r * 0.85),
            c + vec2(r * 0.9, 0.0),
            c + vec2(-r * 0.6, r * 0.85),
        ],
        col,
        Stroke::NONE,
    ));
}

fn draw_pause_glyph(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let w = (r * 0.34).max(2.6);
    let h = r * 1.45;
    p.rect_filled(
        Rect::from_center_size(c + vec2(-r * 0.38, 0.0), vec2(w, h)),
        1.0,
        col,
    );
    p.rect_filled(
        Rect::from_center_size(c + vec2(r * 0.38, 0.0), vec2(w, h)),
        1.0,
        col,
    );
}

fn draw_volume_glyph(p: &egui::Painter, c: Pos2, r: f32, col: Color32, muted: bool) {
    p.add(egui::Shape::convex_polygon(
        vec![
            c + vec2(-r * 0.95, -r * 0.32),
            c + vec2(-r * 0.38, -r * 0.32),
            c + vec2(r * 0.16, -r * 0.82),
            c + vec2(r * 0.16, r * 0.82),
            c + vec2(-r * 0.38, r * 0.32),
            c + vec2(-r * 0.95, r * 0.32),
        ],
        col,
        Stroke::NONE,
    ));
    let s = Stroke::new(1.5, col);
    if muted {
        p.line_segment(
            [c + vec2(r * 0.45, -r * 0.48), c + vec2(r * 1.05, r * 0.48)],
            s,
        );
        p.line_segment(
            [c + vec2(r * 1.05, -r * 0.48), c + vec2(r * 0.45, r * 0.48)],
            s,
        );
    } else {
        for (dx, h) in [(0.52, 0.38), (0.88, 0.72)] {
            let mid = c + vec2(r * (dx + 0.25), 0.0);
            p.line_segment([c + vec2(r * dx, -r * h), mid], s);
            p.line_segment([mid, c + vec2(r * dx, r * h)], s);
        }
    }
}

fn draw_headphones_glyph(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let s = Stroke::new(1.6, col);
    let segs = 10;
    for i in 0..segs {
        let a0 = std::f32::consts::PI + (i as f32 / segs as f32) * std::f32::consts::PI;
        let a1 = std::f32::consts::PI + ((i + 1) as f32 / segs as f32) * std::f32::consts::PI;
        p.line_segment(
            [
                c + vec2(a0.cos() * r * 0.88, a0.sin() * r * 0.82 + r * 0.05),
                c + vec2(a1.cos() * r * 0.88, a1.sin() * r * 0.82 + r * 0.05),
            ],
            s,
        );
    }
    p.rect_filled(
        Rect::from_center_size(c + vec2(-r * 0.82, r * 0.42), vec2(r * 0.48, r * 0.85)),
        1.5,
        col,
    );
    p.rect_filled(
        Rect::from_center_size(c + vec2(r * 0.82, r * 0.42), vec2(r * 0.48, r * 0.85)),
        1.5,
        col,
    );
}

fn draw_cc_glyph(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let s = Stroke::new(1.5, col);
    let box_r = Rect::from_center_size(c, vec2(r * 2.1, r * 1.5));
    p.rect_stroke(box_r, 3.0, s, egui::StrokeKind::Middle);
    for dx in [-r * 0.42, r * 0.36] {
        p.line_segment(
            [
                c + vec2(dx - r * 0.2, -r * 0.22),
                c + vec2(dx + r * 0.16, -r * 0.22),
            ],
            s,
        );
        p.line_segment(
            [
                c + vec2(dx - r * 0.2, -r * 0.22),
                c + vec2(dx - r * 0.2, r * 0.22),
            ],
            s,
        );
        p.line_segment(
            [
                c + vec2(dx - r * 0.2, r * 0.22),
                c + vec2(dx + r * 0.16, r * 0.22),
            ],
            s,
        );
    }
}

fn draw_pip_glyph(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let outer = Rect::from_center_size(c, vec2(r * 2.1, r * 1.5));
    p.rect_stroke(outer, 2.5, Stroke::new(1.5, col), egui::StrokeKind::Middle);
    let inner = Rect::from_min_max(
        egui::pos2(outer.center().x + 0.5, outer.center().y),
        outer.max - vec2(2.5, 2.5),
    );
    p.rect_filled(inner, 1.0, col);
}

fn draw_gear_glyph(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let s = Stroke::new(1.6, col);
    p.circle_stroke(c, r * 0.68, s);
    p.circle_stroke(c, r * 0.28, s);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        p.line_segment(
            [
                c + vec2(a.cos() * r * 0.68, a.sin() * r * 0.68),
                c + vec2(a.cos() * r * 0.98, a.sin() * r * 0.98),
            ],
            Stroke::new(2.0, col),
        );
    }
}

fn draw_fullscreen_glyph(p: &egui::Painter, c: Pos2, r: f32, col: Color32, exit: bool) {
    let s = Stroke::new(1.7, col);
    let e = r * 0.85;
    let m = r * 0.35;
    if exit {
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            p.line_segment([c + vec2(sx * e, sy * m), c + vec2(sx * m, sy * m)], s);
            p.line_segment([c + vec2(sx * m, sy * m), c + vec2(sx * m, sy * e)], s);
        }
    } else {
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            p.line_segment([c + vec2(sx * e, sy * m), c + vec2(sx * e, sy * e)], s);
            p.line_segment([c + vec2(sx * e, sy * e), c + vec2(sx * m, sy * e)], s);
        }
    }
}

pub struct RepliesView<'a> {
    pub parent: &'a str,
    pub items: &'a [Comment],
    pub continuation: Option<&'a str>,
    pub loading: bool,
}

pub const WATCH_COMMENTS_CHEVRON_SECS: f32 = 0.16;

fn draw_comments_sort(
    ui: &mut Ui,
    sorts: &[CommentSortOption],
    loading: bool,
    acts: &mut Vec<UiAction>,
) {
    if sorts.is_empty() {
        return;
    }
    let selected_label = sorts
        .iter()
        .find(|o| o.selected)
        .or_else(|| sorts.first())
        .map_or("Sort", |o| o.label.as_str());
    egui::ComboBox::from_id_salt("watch-comment-sort")
        .selected_text(RichText::new(selected_label).size(12.0))
        .show_ui(ui, |ui| {
            for opt in sorts {
                if ui.selectable_label(opt.selected, &opt.label).clicked()
                    && !opt.selected
                    && !loading
                {
                    acts.push(UiAction::SortComments(opt.token.clone()));
                }
            }
        });
}

fn paint_comments_chevron(p: &egui::Painter, center: Pos2, expand_t: f32, color: Color32) {
    // Rotate a downward chevron smoothly by 180 deg as expand_t goes 0 -> 1.
    let angle = expand_t * std::f32::consts::PI;
    let (sin_a, cos_a) = angle.sin_cos();
    let rot = |dx: f32, dy: f32| {
        Pos2::new(
            center.x + dx * cos_a - dy * sin_a,
            center.y + dx * sin_a + dy * cos_a,
        )
    };
    let st = Stroke::new(1.8, color);
    p.line_segment([rot(-5.0, -2.5), rot(0.0, 2.5)], st);
    p.line_segment([rot(0.0, 2.5), rot(5.0, -2.5)], st);
}

#[allow(clippy::too_many_arguments)]
pub fn watch_comments_section(
    ui: &mut Ui,
    comments: &[Comment],
    sorts: &[CommentSortOption],
    expanded: &HashSet<String>,
    loading: bool,
    height_cache: &mut Vec<(f32, f32)>,
    replies: Option<&RepliesView<'_>>,
    thumbs: &mut ThumbCache,
    collapsible: bool,
    section_expanded: &mut bool,
    acts: &mut Vec<UiAction>,
) -> Option<f32> {
    let divider_col = ui.visuals().window_stroke.color;
    ui.add_space(18.0);
    let top_rule = ui
        .allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover())
        .0;
    ui.painter().line_segment(
        [top_rule.left_center(), top_rule.right_center()],
        Stroke::new(1.0, divider_col),
    );
    ui.add_space(10.0);

    let is_open = if collapsible { *section_expanded } else { true };
    if collapsible {
        let chevron_t = super::design::timed_bool(
            ui,
            egui::Id::unique("watch-comments-chevron"),
            is_open,
            WATCH_COMMENTS_CHEVRON_SECS,
        );
        let row_w = ui.available_width().max(120.0);
        let (hdr_rect, hdr_resp) = ui.allocate_exact_size(vec2(row_w, 34.0), Sense::click());
        hdr_resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, is_open, "Comments")
        });
        if hdr_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if hdr_resp.hovered() || hdr_resp.has_focus() {
            ui.painter().rect_filled(
                hdr_rect,
                CornerRadius::same(7),
                ui.visuals().widgets.hovered.bg_fill.gamma_multiply(0.55),
            );
        }
        let title_gal = ui.painter().layout_no_wrap(
            "Comments".to_owned(),
            egui::FontId::proportional(16.5),
            ui.visuals().text_color(),
        );
        let title_pos = Pos2::new(
            hdr_rect.left() + 2.0,
            hdr_rect.center().y - title_gal.size().y * 0.5,
        );
        let count_x = title_pos.x + title_gal.size().x + 8.0;
        ui.painter()
            .galley(title_pos, title_gal, ui.visuals().text_color());
        ui.painter().text(
            Pos2::new(count_x, hdr_rect.center().y),
            egui::Align2::LEFT_CENTER,
            comments.len().to_string(),
            egui::FontId::proportional(12.0),
            ui.visuals().weak_text_color(),
        );
        paint_comments_chevron(
            ui.painter(),
            Pos2::new(hdr_rect.right() - 14.0, hdr_rect.center().y),
            chevron_t,
            ui.visuals().text_color(),
        );
        if hdr_resp.clicked() {
            *section_expanded = !*section_expanded;
        }
        if !*section_expanded {
            return None;
        }
        if !sorts.is_empty() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    draw_comments_sort(ui, sorts, loading, acts);
                });
            });
        }
    } else {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Comments")
                    .size(17.0)
                    .strong()
                    .color(ui.visuals().text_color()),
            );
            ui.label(
                RichText::new(comments.len().to_string())
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            );
            if !sorts.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    draw_comments_sort(ui, sorts, loading, acts);
                });
            }
        });
    }

    ui.add_space(8.0);
    if loading && comments.is_empty() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("Loading comments...").color(ui.visuals().weak_text_color()));
        });
        return None;
    }
    render_comment_items(
        ui,
        comments,
        expanded,
        height_cache,
        replies,
        thumbs,
        divider_col,
        acts,
    );
    if loading {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new("Loading more comments...")
                    .size(12.0)
                    .color(ui.visuals().weak_text_color()),
            );
        });
    }
    Some(ui.cursor().top())
}

#[allow(clippy::too_many_arguments)]
pub fn comments_section(
    ui: &mut Ui,
    comments: &[Comment],
    sorts: &[CommentSortOption],
    expanded: &HashSet<String>,
    loading: bool,
    has_more: bool,
    height_cache: &mut Vec<(f32, f32)>,
    replies: Option<&RepliesView<'_>>,
    thumbs: &mut ThumbCache,
    acts: &mut Vec<UiAction>,
) -> bool {
    let mut load_more = false;
    let divider_col = ui.visuals().window_stroke.color;
    ui.add_space(18.0);
    let top_rule = ui
        .allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover())
        .0;
    ui.painter().line_segment(
        [top_rule.left_center(), top_rule.right_center()],
        Stroke::new(1.0, divider_col),
    );
    ui.add_space(12.0);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Comments")
                .size(17.0)
                .strong()
                .color(ui.visuals().text_color()),
        );
        ui.label(
            RichText::new(comments.len().to_string())
                .size(12.0)
                .color(ui.visuals().weak_text_color()),
        );
        if !sorts.is_empty() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                draw_comments_sort(ui, sorts, loading, acts);
            });
        }
    });
    ui.add_space(8.0);
    if loading && comments.is_empty() {
        ui.label(RichText::new("Loading comments...").color(ui.visuals().weak_text_color()));
        return false;
    }
    render_comment_items(
        ui,
        comments,
        expanded,
        height_cache,
        replies,
        thumbs,
        divider_col,
        acts,
    );
    if has_more {
        ui.add_space(12.0);
        ui.vertical_centered(|ui| {
            let btn = egui::Button::new(
                RichText::new(if loading {
                    "Loading..."
                } else {
                    "Load more comments"
                })
                .size(12.0),
            )
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(150.0, 34.0));
            let resp = ui.add(btn);
            // Keyboard focus arriving on this button must scroll it into view:
            // PHASE9 recorded focus landing below the visible viewport.
            super::design::scroll_focused_into_view(ui, &resp);
            if resp.clicked() && !loading {
                load_more = true;
            }
        });
    }
    load_more
}

#[allow(clippy::too_many_arguments)]
fn render_comment_items(
    ui: &mut Ui,
    comments: &[Comment],
    expanded: &HashSet<String>,
    height_cache: &mut Vec<(f32, f32)>,
    replies: Option<&RepliesView<'_>>,
    thumbs: &mut ThumbCache,
    divider_col: Color32,
    acts: &mut Vec<UiAction>,
) {
    if height_cache.len() != comments.len() {
        height_cache.resize(comments.len(), (0.0, 0.0));
    }
    let avail_w = ui.available_width();
    let clip = ui.clip_rect();
    for (idx, c) in comments.iter().enumerate() {
        let (cached_w, cached_h) = height_cache[idx];
        let y_top = ui.cursor().top();
        if cached_h > 0.0
            && (cached_w - avail_w).abs() < 2.0
            && (y_top + cached_h < clip.min.y - 40.0 || y_top > clip.max.y + 40.0)
        {
            ui.allocate_space(egui::vec2(avail_w, cached_h));
            continue;
        }
        let resp = ui.vertical(|ui| {
            ui.set_width(avail_w);
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(0, 12))
                .show(ui, |ui| {
                    ui.set_width(avail_w);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 11.0;
                        let (av_rect, _) =
                            ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                        if !c.author_avatar.is_empty() {
                            thumbs.paint(ui, av_rect, &c.author_avatar, 17.0);
                        } else {
                            super::design::paint_initials_avatar(ui, av_rect, &c.author);
                        }
                        ui.vertical(|ui| {
                            ui.set_width((avail_w - 46.0).max(80.0));
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 7.0;
                                ui.label(
                                    RichText::new(&c.author)
                                        .size(12.0)
                                        .strong()
                                        .color(ui.visuals().text_color()),
                                );
                                if !c.published.is_empty() {
                                    ui.label(
                                        RichText::new(&c.published)
                                            .size(11.5)
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                }
                                if c.is_pinned {
                                    comment_badge(ui, "Pinned", ui.visuals().hyperlink_color);
                                }
                                if c.is_edited {
                                    comment_badge(ui, "edited", ui.visuals().weak_text_color());
                                }
                                if c.is_hearted {
                                    comment_badge(ui, "♥ Creator", ui.visuals().error_fg_color);
                                }
                            });
                            let is_long = c.text.len() > 260 || c.text.lines().count() > 4;
                            let is_expanded = expanded.contains(&c.id);
                            if is_long && !is_expanded {
                                let preview: String = c.text.chars().take(240).collect();
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(format!("{preview}..."))
                                            .size(13.0)
                                            .color(ui.visuals().text_color()),
                                    )
                                    .wrap(),
                                );
                                if !c.id.is_empty()
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Read more")
                                                    .size(12.0)
                                                    .strong()
                                                    .color(ui.visuals().hyperlink_color),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                {
                                    acts.push(UiAction::ToggleExpandComment(c.id.clone()));
                                }
                            } else {
                                paint_rich_text_interactive(ui, &c.text, acts);
                                if is_long
                                    && !c.id.is_empty()
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Show less")
                                                    .size(12.0)
                                                    .strong()
                                                    .color(ui.visuals().hyperlink_color),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                {
                                    acts.push(UiAction::ToggleExpandComment(c.id.clone()));
                                }
                            }
                            let show_tools = !c.likes.is_empty()
                                || c.reply_token.is_some()
                                || replies.is_some_and(|r| r.parent == c.id);
                            if show_tools {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    if !c.likes.is_empty() {
                                        ui.label(
                                            RichText::new(format!("👍 {}", c.likes))
                                                .size(11.5)
                                                .color(ui.visuals().weak_text_color()),
                                        );
                                    }
                                    if replies.is_some_and(|r| r.parent == c.id) {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(tr!(phase6_hide_replies))
                                                        .size(12.0)
                                                        .strong()
                                                        .color(ui.visuals().hyperlink_color),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            acts.push(UiAction::HideReplies);
                                        }
                                    } else if let Some(token) = &c.reply_token
                                        && !c.id.is_empty()
                                        && ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(tr!(phase6_show_replies))
                                                        .size(12.0)
                                                        .strong()
                                                        .color(ui.visuals().hyperlink_color),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                    {
                                        acts.push(UiAction::LoadReplies {
                                            parent: c.id.clone(),
                                            token: token.clone(),
                                        });
                                    }
                                });
                            }
                            if let Some(thread) = replies.filter(|reply| reply.parent == c.id) {
                                let fade_t = super::design::timed_appear(
                                    ui,
                                    egui::Id::unique(("replies-fade", c.id.as_str())),
                                    0.18,
                                );
                                ui.scope(|ui| {
                                    if fade_t < 1.0 {
                                        ui.multiply_opacity(fade_t);
                                    }
                                    let left_bar = ui.visuals().window_stroke.color;
                                    egui::Frame::NONE
                                        .inner_margin(egui::Margin {
                                            left: 13,
                                            right: 0,
                                            top: 4,
                                            bottom: 2,
                                        })
                                        .show(ui, |ui| {
                                            let bar_rect = ui.max_rect();
                                            let start_y = ui.cursor().top();
                                            let reply_inner = ui.vertical(|ui| {
                                                egui::ScrollArea::vertical()
                                                    .id_salt(("replies", &c.id))
                                                    .max_height(240.0)
                                                    .show_rows(
                                                        ui,
                                                        42.0,
                                                        thread.items.len(),
                                                        |ui, rows| {
                                                            for reply in &thread.items[rows] {
                                                                ui.horizontal_top(|ui| {
                                                                    ui.spacing_mut()
                                                                        .item_spacing
                                                                        .x = 9.0;
                                                                    let (r_av, _) = ui
                                                                        .allocate_exact_size(
                                                                            egui::vec2(29.0, 29.0),
                                                                            egui::Sense::hover(),
                                                                        );
                                                                    if !reply
                                                                        .author_avatar
                                                                        .is_empty()
                                                                    {
                                                                        thumbs.paint(
                                                                            ui,
                                                                            r_av,
                                                                            &reply.author_avatar,
                                                                            14.5,
                                                                        );
                                                                    } else {
                                                                        super::design::paint_initials_avatar(
                                                                            ui,
                                                                            r_av,
                                                                            &reply.author,
                                                                        );
                                                                    }
                                                                    ui.vertical(|ui| {
                                                                        ui.spacing_mut()
                                                                            .item_spacing
                                                                            .y = 2.0;
                                                                        ui.horizontal_wrapped(
                                                                            |ui| {
                                                                                ui.label(
                                                                                    RichText::new(
                                                                                        &reply
                                                                                            .author,
                                                                                    )
                                                                                    .size(12.0)
                                                                                    .strong(),
                                                                                );
                                                                                if !reply
                                                                                    .published
                                                                                    .is_empty()
                                                                                {
                                                                                    ui.label(
                                                                                        RichText::new(
                                                                                            &reply.published,
                                                                                        )
                                                                                        .size(11.0)
                                                                                        .color(ui.visuals().weak_text_color()),
                                                                                    );
                                                                                }
                                                                                if !reply
                                                                                    .likes
                                                                                    .is_empty()
                                                                                {
                                                                                    ui.label(
                                                                                        RichText::new(format!("👍 {}", reply.likes))
                                                                                            .size(11.0)
                                                                                            .color(ui.visuals().weak_text_color()),
                                                                                    );
                                                                                }
                                                                            },
                                                                        );
                                                                        paint_rich_text_interactive(
                                                                            ui,
                                                                            &reply.text,
                                                                            acts,
                                                                        );
                                                                    });
                                                                });
                                                                ui.add_space(6.0);
                                                            }
                                                        },
                                                    );
                                                if thread.loading {
                                                    ui.spinner();
                                                } else if let Some(token) = thread.continuation
                                                    && ui
                                                        .small_button(tr!(phase6_more_replies))
                                                        .clicked()
                                                {
                                                    acts.push(UiAction::LoadReplies {
                                                        parent: c.id.clone(),
                                                        token: token.to_owned(),
                                                    });
                                                }
                                            });
                                            let end_y = reply_inner.response.rect.bottom();
                                            ui.painter().line_segment(
                                                [
                                                    egui::pos2(bar_rect.left() - 12.0, start_y),
                                                    egui::pos2(bar_rect.left() - 12.0, end_y),
                                                ],
                                                Stroke::new(1.0, left_bar),
                                            );
                                        });
                                });
                            }
                        });
                    });
                });
            let rule = ui
                .allocate_exact_size(vec2(avail_w, 1.0), Sense::hover())
                .0;
            ui.painter().line_segment(
                [rule.left_center(), rule.right_center()],
                Stroke::new(1.0, divider_col.gamma_multiply(0.75)),
            );
        });
        height_cache[idx] = (avail_w, resp.response.rect.height());
    }
}

fn comment_badge(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::NONE
        .stroke(Stroke::new(1.0, ui.visuals().window_stroke.color))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.0).color(color));
        });
}

/// Tolerance (seconds) behind mpv's reported seekable range end while still
/// treating playback as at the live edge (`GoLive` targets `range.end - 0.5`).
const LIVE_EDGE_TOLERANCE_SECS: f64 = 3.0;

/// Returns `(can_jump, behind_live_edge)` using mpv's reported seekable range
/// end (`buffered_ranges.last()`), never full media `duration`.
// shortcut: mpv exposes demuxer cache seekable-ranges, not a manifest live edge;
// upgrade when the player reports an authoritative HLS/DASH live-edge timestamp.
fn live_edge_state(dvr_enabled: bool, status: &PlaybackStatus) -> (bool, bool) {
    if !dvr_enabled || !status.seekable || !status.time_pos.is_finite() {
        return (false, false);
    }
    let Some(range) = status.buffered_ranges.last() else {
        return (false, false);
    };
    if !range.start.is_finite() || !range.end.is_finite() || range.end < range.start {
        return (false, false);
    }
    (
        true,
        (range.end - status.time_pos) > LIVE_EDGE_TOLERANCE_SECS,
    )
}

fn draw_live_indicator(
    ui: &mut Ui,
    dvr_enabled: bool,
    status: &PlaybackStatus,
    acts: &mut Vec<UiAction>,
) -> egui::Response {
    let (can_jump, behind) = live_edge_state(dvr_enabled, status);
    let color = if behind {
        // The video controls sit on a dark scrim even in the light theme.
        Color32::from_gray(220)
    } else {
        super::design::SEEKBAR_COLOR
    };
    let sense = if behind {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.add(
        egui::Label::new(RichText::new("● LIVE").size(12.0).strong().color(color)).sense(sense),
    );
    let resp = if can_jump {
        resp.on_hover_text(tr!(phase6_go_live))
    } else {
        resp
    };
    if behind {
        if resp.clicked() {
            acts.push(UiAction::GoLive);
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

#[cfg(test)]
mod d4b2_live_indicator_tests {
    use super::*;
    use crate::mpv::state::BufferedRange;

    fn dvr_status(time_pos: f64, ranges: Vec<BufferedRange>, seekable: bool) -> PlaybackStatus {
        PlaybackStatus {
            seekable,
            time_pos,
            duration: 3617.5,
            buffered_ranges: ranges,
            ..Default::default()
        }
    }

    fn render_and_optional_click(
        ctx: &egui::Context,
        dvr_enabled: bool,
        status: &PlaybackStatus,
        click_pos: Option<Pos2>,
    ) -> (Rect, Vec<(String, Color32)>, Vec<UiAction>) {
        let mut events = Vec::new();
        if let Some(pos) = click_pos {
            events.push(egui::Event::PointerMoved(pos));
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            });
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0))),
            events,
            ..Default::default()
        };
        let mut rect = Rect::NOTHING;
        let mut acts = Vec::new();
        let mut out = ctx.run_ui(raw, |ui| {
            rect = draw_live_indicator(ui, dvr_enabled, status, &mut acts).rect;
        });
        out.textures_delta.clear();
        let mut texts = Vec::new();
        for cs in &out.shapes {
            if let egui::Shape::Text(t) = &cs.shape {
                let color = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map_or(t.fallback_color, |s| s.format.color);
                texts.push((t.galley.job.text.clone(), color));
            }
        }
        (rect, texts, acts)
    }

    #[test]
    fn live_edge_state_uses_seekable_range_not_duration() {
        let range = vec![BufferedRange {
            start: 3000.0,
            end: 3600.0,
        }];
        assert_eq!(
            live_edge_state(true, &dvr_status(3599.5, range.clone(), true)),
            (true, false)
        );
        assert_eq!(
            live_edge_state(true, &dvr_status(3597.0, range.clone(), true)),
            (true, false)
        );
        assert_eq!(
            live_edge_state(true, &dvr_status(3596.9, range.clone(), true)),
            (true, true)
        );
        assert_eq!(
            live_edge_state(true, &dvr_status(3500.0, range.clone(), true)),
            (true, true)
        );
        assert_eq!(
            live_edge_state(false, &dvr_status(3500.0, range.clone(), true)),
            (false, false)
        );
        assert_eq!(
            live_edge_state(true, &dvr_status(3500.0, range, false)),
            (false, false)
        );
        assert_eq!(
            live_edge_state(true, &dvr_status(3500.0, Vec::new(), true)),
            (false, false)
        );
        assert_eq!(
            live_edge_state(
                true,
                &dvr_status(
                    f64::NAN,
                    vec![BufferedRange {
                        start: 3000.0,
                        end: 3600.0,
                    }],
                    true,
                ),
            ),
            (false, false)
        );
        assert_eq!(
            live_edge_state(
                true,
                &dvr_status(
                    3500.0,
                    vec![BufferedRange {
                        start: 3600.0,
                        end: 3000.0,
                    }],
                    true,
                ),
            ),
            (false, false)
        );
    }

    #[test]
    fn live_indicator_uses_light_grey_on_the_dark_scrim_in_light_mode() {
        let ctx = egui::Context::default();
        ctx.set_theme(egui::ThemePreference::Light);
        let range = vec![BufferedRange {
            start: 3000.0,
            end: 3600.0,
        }];
        let behind = dvr_status(3500.0, range, true);
        let (_, texts, _) = render_and_optional_click(&ctx, true, &behind, None);
        let grey = Color32::from_gray(220);
        assert_eq!(texts, vec![("● LIVE".to_owned(), grey)]);
    }

    #[test]
    fn live_indicator_color_and_click_follow_live_edge() {
        let ctx = egui::Context::default();
        let red = crate::ui::design::SEEKBAR_COLOR;
        let grey = Color32::from_gray(220);
        let range = vec![BufferedRange {
            start: 3000.0,
            end: 3600.0,
        }];

        // At live edge -> original red ● LIVE, click does not emit GoLive.
        let at_edge = dvr_status(3599.5, range.clone(), true);
        let (rect, texts, acts) = render_and_optional_click(&ctx, true, &at_edge, None);
        assert_eq!(texts, vec![("● LIVE".to_owned(), red)]);
        assert!(acts.is_empty());
        let (_, _, acts) = render_and_optional_click(&ctx, true, &at_edge, Some(rect.center()));
        assert!(acts.is_empty());

        // Behind live edge -> grey ● LIVE, click emits GoLive.
        let behind = dvr_status(3500.0, range, true);
        let (rect, texts, acts) = render_and_optional_click(&ctx, true, &behind, None);
        assert_eq!(texts, vec![("● LIVE".to_owned(), grey)]);
        assert!(acts.is_empty());
        let (_, _, acts) = render_and_optional_click(&ctx, true, &behind, Some(rect.center()));
        assert!(matches!(acts.as_slice(), [UiAction::GoLive]));

        // Returns to red only after playback reaches the live edge.
        let (_, texts, _) = render_and_optional_click(&ctx, true, &at_edge, None);
        assert_eq!(texts, vec![("● LIVE".to_owned(), red)]);

        // Non-DVR and missing live-edge ranges stay red and non-interactive.
        let (rect, texts, _) = render_and_optional_click(&ctx, false, &behind, None);
        assert_eq!(texts, vec![("● LIVE".to_owned(), red)]);
        let (_, _, acts) = render_and_optional_click(&ctx, false, &behind, Some(rect.center()));
        assert!(acts.is_empty());

        let no_ranges = dvr_status(3500.0, Vec::new(), true);
        let (rect, texts, _) = render_and_optional_click(&ctx, true, &no_ranges, None);
        assert_eq!(texts, vec![("● LIVE".to_owned(), red)]);
        let (_, _, acts) = render_and_optional_click(&ctx, true, &no_ranges, Some(rect.center()));
        assert!(acts.is_empty());
    }

    #[test]
    fn settings_popup_follows_light_and_dark_themes_with_preserved_alpha() {
        let ctx = egui::Context::default();
        let stage = Rect::from_min_size(Pos2::ZERO, vec2(960.0, 540.0));
        let status = PlaybackStatus {
            duration: 120.0,
            time_pos: 10.0,
            ..Default::default()
        };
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
        let variants: &[(u64, Vec<u64>)] = &[];
        let chapters: &[crate::api::Chapter] = &[];
        let captions: &[crate::api::CaptionTrack] = &[];
        let tracks: &[crate::streams::quality::AudioTrackChoice] = &[];
        let devices: &[crate::mpv::AudioDeviceEntry] = &[];
        let ctrl = WatchControls {
            status: &status,
            is_live: false,
            dvr_enabled: false,
            quality: QualityMode::Auto,
            variants,
            playing_tier: 0,
            has_hls: false,
            audio_tracks: tracks,
            selected_audio_lang: None,
            captions,
            translation_languages: &[],
            selected_caption: None,
            selected_tlang: None,
            sub_font_scale: 1.0,
            sub_bottom_margin: 0.0,
            sub_bg_alpha: 180,
            chapters,
            sponsor_segments: &[],
            sponsor_skip: false,
            sb_categories: "",
            sb_channel_excluded: false,
            ryd_enabled: false,
            dearrow_enabled: false,
            repeat_mode: RepeatMode::Off,
            autoplay_policy: AutoplayPolicy::Off,
            fullscreen: false,
            pip_open: false,
            audio_only: false,
            volume: 100.0,
            speed: 1.0,
            loudnorm: false,
            tone_mapping: ToneMapping::Hable,
            safe_mode: false,
            interpolation: false,
            audio_devices: devices,
            selected_audio_device: "auto",
            show_stats: false,
            buffer_profile: BufferProfile::Balanced,
            power_mode: PowerMode::Balanced,
        };
        let mut popup = WatchPopupState {
            open: Some(WatchPopupKind::Settings),
            page: SettingsPage::Main,
            opened_at: 0.0,
        };
        for (idx, (scheme, dark, want_bg)) in [
            (
                crate::storage::global::Scheme::Light,
                false,
                Color32::from_rgba_unmultiplied(248, 248, 248, 212),
            ),
            (
                crate::storage::global::Scheme::Dark,
                true,
                Color32::from_rgba_unmultiplied(8, 8, 8, 212),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            crate::ui::design::install(&ctx, scheme, true);
            let mut acts = Vec::new();
            let base = idx as f64 * 10.0;
            let mut out = egui::FullOutput::default();
            for dt in [0.9, 1.0] {
                out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(stage),
                        time: Some(base + dt),
                        ..Default::default()
                    },
                    |_ui| {
                        draw_active_popup(
                            &ctx,
                            stage,
                            stage.bottom() - 56.0,
                            &ctrl,
                            &mut popup,
                            None,
                            None,
                            base + dt,
                            &mut acts,
                        );
                    },
                );
                out.textures_delta.clear();
            }
            assert!(
                has_fill(&out, want_bg),
                "dark={dark} gear menu missing {want_bg:?}"
            );
            let cols = text_colors(&out, "Quality");
            assert!(!cols.is_empty(), "dark={dark} Quality row missing");
            for c in cols {
                assert!(
                    if dark { lum(c) > 0.6 } else { lum(c) < 0.25 },
                    "dark={dark} unreadable gear menu text {c:?}"
                );
            }
        }
    }
}
