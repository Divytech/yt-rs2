use super::helpers::{UiAction, WatchControls, fmt_time};
use eframe::egui::{self, Color32, CornerRadius, Rect, Stroke, Ui, pos2, vec2};

const TIMELINE_BASE_H: f32 = 4.0;
const TIMELINE_HOVER_H: f32 = 6.0;
const HANDLE_BASE_R: f32 = 6.0; // 12 px diameter
const HANDLE_HOVER_R: f32 = 7.0; // 14 px diameter
const SPONSOR_COLOR: Color32 = Color32::from_rgb(0x36, 0xCF, 0xA4);

fn fraction(time: f64, duration: f64) -> f32 {
    if duration > 0.0 {
        (time / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

/// D4B.1: seekbar interactivity. Finite/archived broadcasts seek normally;
/// an active broadcast is interactive only with DVR support *and* reported
/// seekable ranges (mpv's cached seekable regions). The emitted targets are
/// range-validated again in the app layer before any seek is issued.
fn timeline_seekable(
    is_live: bool,
    dvr_enabled: bool,
    seekable: bool,
    duration: f64,
    has_seekable_ranges: bool,
) -> bool {
    seekable && duration > 0.0 && (!is_live || (dvr_enabled && has_seekable_ranges))
}

/// Renders the Watch player seekbar (`4 px` default / `6 px` hovered, `12–14 px`
/// handle, `#FF0033` accent, buffered ranges, SponsorBlock segments, chapter ticks).
/// Returns `true` while the user is actively dragging/scrubbing.
pub fn timeline(ui: &mut Ui, ctrl: &WatchControls<'_>, acts: &mut Vec<UiAction>) -> bool {
    let duration = ctrl.status.duration;
    let seekable = timeline_seekable(
        ctrl.is_live,
        ctrl.dvr_enabled,
        ctrl.status.seekable,
        duration,
        !ctrl.status.buffered_ranges.is_empty(),
    );
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 24.0),
        if seekable {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::hover()
        },
    );
    let track = rect.shrink2(vec2(7.0, 0.0));
    let x = |time: f64| track.left() + fraction(time, duration) * track.width();
    let time_at = |point: egui::Pos2| {
        ((point.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0) as f64 * duration
    };
    let active_drag = seekable && response.dragged();
    let pos = if seekable && (response.dragged() || response.drag_stopped() || response.clicked()) {
        let current = response
            .interact_pointer_pos()
            .map_or(ctrl.status.time_pos, time_at);
        if response.dragged() {
            acts.push(UiAction::ScrubSeek(current));
        } else {
            acts.push(UiAction::Seek(current));
        }
        current
    } else {
        ctrl.status.time_pos
    };

    let t = super::design::motion(
        ui,
        response.id,
        seekable && (response.hovered() || response.dragged() || response.has_focus()),
    );
    let track_h = TIMELINE_BASE_H + (TIMELINE_HOVER_H - TIMELINE_BASE_H) * t;
    let track_r = CornerRadius::same((track_h * 0.5).ceil() as u8);
    let cy = track.center().y;
    let y0 = cy - track_h * 0.5;
    let y1 = cy + track_h * 0.5;
    let p = ui.painter();
    let v = ui.visuals();

    let bar = |start: f64, end: f64, color: Color32, rounded: bool| {
        let xs = x(start);
        let xe = x(end).max(xs);
        if xe > xs {
            p.rect_filled(
                Rect::from_min_max(pos2(xs, y0), pos2(xe, y1)),
                if rounded { track_r } else { CornerRadius::ZERO },
                color,
            );
        }
    };

    // Background track (~21% white, matches HTML #ffffff35).
    p.rect_filled(
        Rect::from_min_max(pos2(track.left(), y0), pos2(track.right(), y1)),
        track_r,
        Color32::from_white_alpha(53),
    );
    if seekable {
        for range in &ctrl.status.buffered_ranges {
            if range.end > range.start {
                bar(
                    range.start,
                    range.end,
                    Color32::from_rgba_unmultiplied(0xBE, 0xC9, 0xD1, 0x80),
                    true,
                );
            }
        }
        bar(0.0, pos, super::design::SEEKBAR_COLOR, true);
        if ctrl.sponsor_skip {
            for segment in ctrl.sponsor_segments {
                bar(segment.start, segment.end, SPONSOR_COLOR, false);
            }
        }
        for chapter in ctrl.chapters {
            if chapter.secs > 0.0 && chapter.secs < duration {
                let cx = x(chapter.secs);
                p.rect_filled(
                    Rect::from_min_max(pos2(cx - 1.0, y0 - 1.0), pos2(cx + 1.0, y1 + 1.0)),
                    CornerRadius::ZERO,
                    Color32::from_rgb(0x11, 0x1B, 0x22),
                );
            }
        }
        let hx = x(pos);
        let hr = HANDLE_BASE_R + (HANDLE_HOVER_R - HANDLE_BASE_R) * t;
        // Subtle translucent halo around the seek handle (#ff00332b).
        p.circle_filled(
            pos2(hx, cy),
            hr + 3.0,
            Color32::from_rgba_unmultiplied(0xFF, 0x00, 0x33, 0x2B),
        );
        p.circle_filled(pos2(hx, cy), hr, super::design::SEEKBAR_COLOR);
        response.widget_info(|| egui::WidgetInfo::slider(true, pos, "Seek"));
        if response.has_focus() {
            p.rect_stroke(rect, 4, v.selection.stroke, egui::StrokeKind::Inside);
            for (key, delta) in [(egui::Key::ArrowLeft, -5.0), (egui::Key::ArrowRight, 5.0)] {
                if ui.input(|i| i.key_pressed(key)) {
                    acts.push(UiAction::Seek((pos + delta).clamp(0.0, duration)));
                }
            }
        }
        if let Some(point) = response.hover_pos() {
            let target = time_at(point);
            let mut label = fmt_time(target);
            if let Some(ch) = ctrl.chapters.iter().rev().find(|c| c.secs <= target) {
                label.push_str("  ·  ");
                label.push_str(&ch.title);
            }
            response.on_hover_text(label);
        }
    } else if ctrl.is_live {
        p.rect_filled(
            Rect::from_min_max(pos2(track.left(), y0), pos2(track.right(), y1)),
            track_r,
            super::design::SEEKBAR_COLOR,
        );
    }
    let _ = Stroke::NONE;
    active_drag
}

#[test]
fn timeline_seekable_reflects_broadcast_kind_and_dvr_ranges() {
    // Ordinary/archived finite: seekable whenever mpv says so.
    assert!(timeline_seekable(false, false, true, 1344.0, false));
    assert!(!timeline_seekable(false, false, false, 1344.0, true));
    assert!(!timeline_seekable(false, false, true, 0.0, true));
    // Active live without DVR: never interactive.
    assert!(!timeline_seekable(true, false, true, 3600.0, true));
    // Active DVR live: interactive only with reported seekable ranges.
    assert!(timeline_seekable(true, true, true, 3600.0, true));
    assert!(!timeline_seekable(true, true, true, 3600.0, false));
    assert!(!timeline_seekable(true, true, false, 3600.0, true));
}

#[test]
fn progress_clamps_to_finite_track() {
    assert_eq!(fraction(4.0, 0.0), 0.0);
    assert_eq!(fraction(-1.0, 20.0), 0.0);
    assert_eq!(fraction(10.0, 20.0), 0.5);
    assert_eq!(fraction(21.0, 20.0), 1.0);
}
