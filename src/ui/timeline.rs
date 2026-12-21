use super::helpers::{UiAction, WatchControls, fmt_time};
use eframe::egui::{self, Stroke, Ui, pos2, vec2};

fn fraction(time: f64, duration: f64) -> f32 {
    if duration > 0.0 {
        (time / duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

pub fn timeline(ui: &mut Ui, ctrl: &WatchControls<'_>, acts: &mut Vec<UiAction>) {
    let duration = ctrl.status.duration;
    let seekable = !ctrl.is_live && ctrl.status.seekable && duration > 0.0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 20.0),
        if seekable {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::hover()
        },
    );
    let track = rect.shrink2(vec2(6.0, 0.0));
    let x = |time| track.left() + fraction(time, duration) * track.width();
    let time = |point: egui::Pos2| {
        ((point.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0) as f64 * duration
    };
    let pos = if seekable && (response.dragged() || response.drag_stopped() || response.clicked()) {
        let current = response
            .interact_pointer_pos()
            .map_or(ctrl.status.time_pos, time);
        if response.dragged() {
            acts.push(UiAction::ScrubSeek(current));
        } else {
            acts.push(UiAction::Seek(current));
        }
        current
    } else {
        ctrl.status.time_pos
    };
    let p = ui.painter();
    let cy = track.center().y;
    let bar = |start, end, color| {
        p.line_segment(
            [pos2(x(start), cy), pos2(x(end), cy)],
            Stroke::new(4.0, color),
        )
    };
    let v = ui.visuals();
    p.hline(
        track.x_range(),
        cy,
        Stroke::new(4.0, v.widgets.hovered.bg_fill),
    );
    if seekable {
        for range in &ctrl.status.buffered_ranges {
            if range.end > range.start {
                bar(range.start, range.end, v.weak_text_color());
            }
        }
        bar(0.0, pos, super::design::SEEKBAR_COLOR);
        if ctrl.sponsor_skip {
            for segment in ctrl.sponsor_segments {
                bar(segment.start, segment.end, v.hyperlink_color);
            }
        }
        for chapter in ctrl.chapters {
            if chapter.secs > 0.0 && chapter.secs < duration {
                p.vline(
                    x(chapter.secs),
                    cy - 4.0..=cy + 4.0,
                    Stroke::new(2.0, v.panel_fill),
                );
            }
        }
        let t = super::design::motion(
            ui,
            response.id,
            response.hovered() || response.dragged() || response.has_focus(),
        );
        p.circle_filled(
            pos2(x(pos), cy),
            4.0 + 2.0 * t,
            super::design::SEEKBAR_COLOR,
        );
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
            let target = time(point);
            let mut label = fmt_time(target);
            if let Some(ch) = ctrl.chapters.iter().rev().find(|c| c.secs <= target) {
                label.push_str("  ·  ");
                label.push_str(&ch.title);
            }
            response.on_hover_text(label);
        }
    }
}

#[test]
fn progress_clamps_to_finite_track() {
    assert_eq!(fraction(4.0, 0.0), 0.0);
    assert_eq!(fraction(-1.0, 20.0), 0.0);
    assert_eq!(fraction(10.0, 20.0), 0.5);
    assert_eq!(fraction(21.0, 20.0), 1.0);
}
